#![forbid(unsafe_code)]

mod page;
mod text;

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use caudex_core::{DocumentReader, ReadEvent, Section as DocumentSection};
use onenote_parser::{
    Parser,
    section::{Section, SectionEntry},
    warn::Report,
};
use typed_path::{PathType, TypedPath};

type Receiver<'a> = dyn FnMut(ReadEvent) -> Result<()> + 'a;

pub struct OneNoteReader;

impl DocumentReader<&Path> for OneNoteReader {
    fn read(&self, input: &Path, visit: &mut Receiver<'_>) -> Result<()> {
        let input = input
            .canonicalize()
            .with_context(|| format!("cannot open input {}", input.display()))?;
        if input.is_dir() {
            let mut paths = Vec::new();
            find_sections(&input, &mut paths, 0)?;
            if paths.is_empty() {
                bail!("no .one sections found in {}", input.display());
            }
            for path in paths {
                let relative = path.strip_prefix(&input)?;
                let hierarchy = std::iter::once(file_label(&input))
                    .chain(
                        relative
                            .parent()
                            .into_iter()
                            .flat_map(Path::components)
                            .map(|part| part.as_os_str().to_string_lossy().into_owned()),
                    )
                    .collect();
                match parse_section(&path) {
                    Ok(section) => emit_section(&section, hierarchy, visit)?,
                    Err(error) => visit(ReadEvent::Finding(format!("{error:#}")))?,
                }
            }
            return Ok(());
        }

        match extension(&input).as_str() {
            "one" => emit_section(&parse_section(&input)?, Vec::new(), visit),
            "onetoc2" => {
                check_size(&input)?;
                let notebook = Parser::new()
                    .parse_notebook(typed(&input))
                    .with_context(|| {
                        format!("cannot parse OneNote notebook {}", input.display())
                    })?;
                let root = input
                    .parent()
                    .map_or_else(|| file_label(&input), file_label);
                warnings(notebook.report(), &root, visit)?;
                emit_entries(notebook.entries(), &[root], visit)
            }
            "onepkg" => {
                check_size(&input)?;
                let notebook = Parser::new()
                    .parse_package(typed(&input))
                    .with_context(|| format!("cannot parse OneNote package {}", input.display()))?;
                let root = file_label(&input);
                warnings(notebook.report(), &root, visit)?;
                emit_entries(notebook.entries(), &[root], visit)
            }
            _ => bail!(
                "unsupported input {}; expected .one, .onetoc2, .onepkg or a directory",
                input.display()
            ),
        }
    }
}

const MAX_SECTION_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DIRECTORY_DEPTH: usize = 64;
const MAX_SECTIONS: usize = 10_000;

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn file_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || "Notebook".into(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn typed(path: &Path) -> TypedPath<'_> {
    let kind = if cfg!(windows) {
        PathType::Windows
    } else {
        PathType::Unix
    };
    TypedPath::new(path.as_os_str().as_encoded_bytes(), kind)
}

fn check_size(path: &Path) -> Result<()> {
    let metadata = path.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_SECTION_BYTES {
        bail!(
            "{} must be a regular OneNote file at most 512 MiB",
            path.display()
        );
    }
    Ok(())
}

fn parse_section(path: &Path) -> Result<Section> {
    check_size(path)?;
    Parser::new().parse_section(typed(path)).with_context(|| {
        format!(
            "cannot parse OneNote section {} (damaged, encrypted or unsupported OneNote data)",
            path.display()
        )
    })
}

fn find_sections(dir: &Path, paths: &mut Vec<PathBuf>, depth: usize) -> Result<()> {
    if depth > MAX_DIRECTORY_DEPTH {
        bail!(
            "directory nesting exceeds {MAX_DIRECTORY_DEPTH} levels at {}",
            dir.display()
        );
    }
    let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let kind = entry.file_type()?;
        if kind.is_dir() && entry.file_name() != "OneNote_RecycleBin" {
            find_sections(&entry.path(), paths, depth + 1)?;
        } else if kind.is_file() && extension(&entry.path()) == "one" {
            if paths.len() == MAX_SECTIONS {
                bail!("input contains more than {MAX_SECTIONS} sections");
            }
            paths.push(entry.path());
        }
    }
    Ok(())
}

fn warnings(report: &Report, location: &str, visit: &mut Receiver<'_>) -> Result<()> {
    for warning in report.warnings() {
        let page = warning
            .page()
            .map(|(_, title)| format!(" / {title}"))
            .unwrap_or_default();
        visit(ReadEvent::Finding(format!(
            "{location}{page}: {}",
            warning.message()
        )))?;
    }
    Ok(())
}

fn emit_entries(
    entries: &[SectionEntry],
    hierarchy: &[String],
    visit: &mut Receiver<'_>,
) -> Result<()> {
    for entry in entries {
        match entry {
            SectionEntry::Section(section) => emit_section(section, hierarchy.to_vec(), visit)?,
            SectionEntry::SectionGroup(group) => {
                let mut child = hierarchy.to_vec();
                child.push(group.display_name().to_owned());
                warnings(group.report(), &child.join(" / "), visit)?;
                emit_entries(group.entries(), &child, visit)?;
            }
        }
    }
    Ok(())
}

fn emit_section(
    section: &Section,
    mut hierarchy: Vec<String>,
    visit: &mut Receiver<'_>,
) -> Result<()> {
    hierarchy.push(section.display_name().to_owned());
    warnings(section.report(), &hierarchy.join(" / "), visit)?;
    let pages = section
        .page_series()
        .iter()
        .flat_map(|series| series.pages())
        .map(page::convert)
        .collect::<Result<Vec<_>>>()?;
    if pages.is_empty() {
        return visit(ReadEvent::Finding(format!(
            "{}: section has no readable pages",
            hierarchy.join(" / ")
        )));
    }
    visit(ReadEvent::Section(DocumentSection { hierarchy, pages }))
}
