#![forbid(unsafe_code)]

mod output;

use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use caudex_core::{
    DocumentReader, DocumentReport, ReadEvent, Report, ReportStatus, Section, safe_name,
};
use caudex_onenote::OneNoteReader;
use caudex_speedynote::{Mode, Paper, write_document, write_document_with_paper};
use clap::{Args, Parser, Subcommand, ValueEnum};
use output::{FolderSink, Format, InspectSink, ZipSink};
use tempfile::NamedTempFile;

#[derive(Parser)]
#[command(version, about = "Caudex (活页) — Your notes, without borders.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert OneNote notes to editable SpeedyNote notebooks.
    Convert(Convert),
    /// Preview the object counts and conversion findings.
    Inspect {
        input: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long, value_enum, default_value = "edgeless")]
        mode: CanvasMode,
    },
    /// List the supported formats.
    Formats,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("destination").required(true).args(["output", "output_dir"])))]
struct Convert {
    input: PathBuf,
    #[arg(short, long, value_name = "PATH")]
    output: Option<PathBuf>,
    #[arg(long, value_name = "NEW_DIRECTORY")]
    output_dir: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "onenote")]
    from: SourceFormat,
    #[arg(long, value_enum, default_value = "speedynote")]
    to: TargetFormat,
    /// Container format for --output-dir (defaults to snbx).
    #[arg(long, value_enum)]
    format: Option<Format>,
    /// Default is paged for -o, edgeless for --output-dir.
    #[arg(long, value_enum)]
    mode: Option<CanvasMode>,
    /// Use SpeedyNote's dark grid paper and export black ink and text as white.
    #[arg(long)]
    dark_grid: bool,
    #[arg(long)]
    strict: bool,
    #[arg(long, value_name = "JSON")]
    report: Option<PathBuf>,
    #[arg(long)]
    overwrite: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum SourceFormat {
    Onenote,
}
#[derive(Clone, Copy, ValueEnum)]
enum TargetFormat {
    Speedynote,
}
#[derive(Clone, Copy, ValueEnum)]
enum CanvasMode {
    Edgeless,
    Paged,
}
impl From<CanvasMode> for Mode {
    fn from(mode: CanvasMode) -> Self {
        match mode {
            CanvasMode::Edgeless => Mode::Edgeless,
            CanvasMode::Paged => Mode::Paged,
        }
    }
}

enum Destination {
    Single { path: PathBuf, format: Format },
    Batch { path: PathBuf, format: Format },
}

impl Destination {
    fn path(&self) -> &Path {
        match self {
            Self::Single { path, .. } | Self::Batch { path, .. } => path,
        }
    }
}

fn main() -> std::process::ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Caudex: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<()> {
    match command {
        Command::Formats => {
            println!("Input   OneNote .one, .onetoc2, .onepkg, directory of .one sections");
            println!("Output  SpeedyNote .snb (directory), .snbx (ZIP), bundle format 3");
            println!("Modes   edgeless (notebook per page), paged (notebook per section)");
        }
        Command::Inspect { input, json, mode } => {
            let mut sink = InspectSink;
            let report = process(&input, mode.into(), |_, _, name, pages, mode| {
                Ok((None, write_document(name, pages, mode, &mut sink)?))
            })?;
            if json {
                serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
                println!();
            } else {
                print_report(&report);
            }
            ensure!(!report.documents.is_empty(), "no readable OneNote pages");
        }
        Command::Convert(options) => convert(options)?,
    }
    Ok(())
}

fn convert(options: Convert) -> Result<()> {
    let destination = match (options.output, options.output_dir) {
        (Some(path), None) => {
            let path = output::absolute_target(&path)?;
            let format = Format::from_path(&path)?;
            ensure!(
                options.format.is_none_or(|specified| specified == format),
                "--format conflicts with the output extension"
            );
            output::check_target(&path, format == Format::Snb, options.overwrite)?;
            Destination::Single { path, format }
        }
        (None, Some(path)) => {
            let path = output::absolute_target(&path)?;
            output::check_new_directory(&path)?;
            Destination::Batch {
                path,
                format: options.format.unwrap_or(Format::Snbx),
            }
        }
        _ => bail!("choose -o or --output-dir"),
    };
    let mode = options.mode.map(Mode::from).unwrap_or(match destination {
        Destination::Single { .. } => Mode::Paged,
        Destination::Batch { .. } => Mode::Edgeless,
    });
    let paper = if options.dark_grid {
        Paper::DarkGrid
    } else {
        Paper::Light
    };

    let input = options
        .input
        .canonicalize()
        .with_context(|| format!("cannot open input {}", options.input.display()))?;
    ensure!(
        !input.starts_with(destination.path()),
        "output path overlaps the OneNote input"
    );

    let report_path = options
        .report
        .as_deref()
        .map(output::absolute_target)
        .transpose()?;
    if let Some(path) = &report_path {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
            "report path must end in .json"
        );
        ensure!(
            !path.starts_with(destination.path())
                && !destination.path().starts_with(path)
                && !input.starts_with(path),
            "report path overlaps the input or output"
        );
        output::check_target(path, false, options.overwrite)?;
    }

    let parent = destination
        .path()
        .parent()
        .context("output has no parent")?;
    let staging = tempfile::Builder::new()
        .prefix(".caudex-")
        .tempdir_in(parent)?;
    let staged_batch = staging.path().join("result");
    if matches!(destination, Destination::Batch { .. }) {
        std::fs::create_dir(&staged_batch)?;
    }
    let mut single_file = None;
    let mut single_bundle = None;
    let mut report = process(
        &input,
        mode,
        |location, index, name, pages, mode| match &destination {
            Destination::Single { path, format } => {
                ensure!(
                    single_file.is_none() && single_bundle.is_none(),
                    "input maps to multiple documents; use --output-dir or convert a single section in paged mode"
                );
                let path_name = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Caudex");
                let findings = if *format == Format::Snb {
                    let dir = staging.path().join("bundle");
                    output::create_bundle(&dir, mode)?;
                    let result =
                        write_document_with_paper(name, pages, mode, paper, &mut FolderSink(&dir))?;
                    single_bundle = Some(dir);
                    result
                } else {
                    let mut file = NamedTempFile::new_in(staging.path())?;
                    let result = archive(file.as_file_mut(), path_name, name, pages, mode, paper)?;
                    single_file = Some(file);
                    result
                };
                Ok((Some(path.display().to_string()), findings))
            }
            Destination::Batch { path, format } => {
                let mut relative = PathBuf::new();
                for component in &location[..location.len().saturating_sub(1)] {
                    relative.push(format!("Group - {}", safe_name(component)));
                }
                let section = location.last().map(String::as_str).unwrap_or("Section");
                relative.push(format!("{:04} - {}", index.0, safe_name(section)));
                let stem = format!("{:04} - {}", index.1, safe_name(name));
                relative.push(format!("{}.{}", stem, format.extension()));
                let target = staged_batch.join(&relative);
                std::fs::create_dir_all(target.parent().context("missing bundle parent")?)?;
                let findings = if *format == Format::Snb {
                    output::create_bundle(&target, mode)?;
                    write_document_with_paper(name, pages, mode, paper, &mut FolderSink(&target))?
                } else {
                    archive(
                        &mut File::create_new(&target)?,
                        &stem,
                        name,
                        pages,
                        mode,
                        paper,
                    )?
                };
                Ok((Some(path.join(relative).display().to_string()), findings))
            }
        },
    )?;

    let refused = (options.strict && report.has_losses()) || report.documents.is_empty();
    report.status = if refused {
        ReportStatus::Rejected
    } else {
        ReportStatus::Converted
    };
    if refused {
        for document in &mut report.documents {
            document.output = None;
        }
    }
    let staged_report = if let Some(path) = report_path {
        let mut file = NamedTempFile::new_in(path.parent().context("report has no parent")?)?;
        serde_json::to_writer_pretty(file.as_file_mut(), &report)?;
        file.write_all(b"\n")?;
        Some((file, path))
    } else {
        None
    };
    if refused {
        if let Some((file, path)) = staged_report {
            output::publish_file(file, &path, options.overwrite)?;
        }
        print_report(&report);
        if report.documents.is_empty() {
            bail!("no readable OneNote pages");
        }
        bail!("strict mode rejected conversion findings; no SpeedyNote output was published");
    }

    let published = match destination {
        Destination::Single { path, .. } => {
            if let Some(file) = single_file {
                output::publish_file(file, &path, options.overwrite)
            } else if let Some(dir) = single_bundle {
                output::publish_directory(&dir, &path, options.overwrite)
            } else {
                bail!("no staged document");
            }
        }
        Destination::Batch { path, .. } => output::publish_directory(&staged_batch, &path, false),
    };
    published?;
    if let Some((file, path)) = staged_report {
        output::publish_file(file, &path, options.overwrite)
            .context("SpeedyNote output was published, but report publication failed")?;
    }
    print_report(&report);
    Ok(())
}

fn archive(
    file: &mut File,
    root: &str,
    name: &str,
    pages: Vec<caudex_core::Page>,
    mode: Mode,
    paper: Paper,
) -> Result<Vec<caudex_core::PageReport>> {
    let mut sink = ZipSink::new(file, root);
    let findings = write_document_with_paper(name, pages, mode, paper, &mut sink)?;
    sink.finish()?;
    Ok(findings)
}

fn process(
    input: &Path,
    mode: Mode,
    mut document: impl FnMut(
        &[String],
        (usize, usize),
        &str,
        Vec<caudex_core::Page>,
        Mode,
    ) -> Result<(Option<String>, Vec<caudex_core::PageReport>)>,
) -> Result<Report> {
    let mut report = Report::default();
    let mut section_index = 0;
    OneNoteReader.read(input, &mut |event| {
        let Section { hierarchy, pages } = match event {
            ReadEvent::Finding(message) => {
                report.input_findings.push(message);
                return Ok(());
            }
            ReadEvent::Section(section) => section,
        };
        section_index += 1;
        let mut emit = |name: &str, ordinal: usize, pages| -> Result<()> {
            let (output, pages) =
                document(&hierarchy, (section_index, ordinal), name, pages, mode)?;
            report.documents.push(DocumentReport {
                hierarchy: hierarchy.clone(),
                output,
                pages,
            });
            Ok(())
        };
        if mode == Mode::Paged {
            emit(
                hierarchy.last().map(String::as_str).unwrap_or("Section"),
                1,
                pages,
            )?;
        } else {
            for (index, page) in pages.into_iter().enumerate() {
                let title = page.metadata.title.clone();
                emit(&title, index + 1, vec![page])?;
            }
        }
        Ok(())
    })?;
    Ok(report)
}

fn print_report(report: &Report) {
    for warning in &report.input_findings {
        println!("Input warning: {warning}");
    }
    for document in &report.documents {
        if let Some(output) = &document.output {
            println!("{output}");
        }
        for page in &document.pages {
            let counts = &page.counts;
            println!(
                "  {} (level {}): {} source strokes → {} native, {} of {} points with pressure, {} images, {} text boxes, {} attachments",
                page.metadata.title,
                page.metadata.level,
                counts.strokes,
                counts.native_strokes,
                counts.points_with_pressure,
                counts.points,
                counts.images,
                counts.text_blocks,
                counts.attachments
            );
            for finding in &page.findings {
                println!(
                    "    {:?} ×{}: {}",
                    finding.fidelity, finding.count, finding.message
                );
            }
        }
    }
}
