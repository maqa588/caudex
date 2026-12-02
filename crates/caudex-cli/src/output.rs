use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use caudex_core::{BundleSink, safe_name};
use caudex_speedynote::Mode;
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Snb,
    Snbx,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Snb => "snb",
            Self::Snbx => "snbx",
        }
    }

    pub fn from_path(path: &Path) -> Result<Self> {
        match path
            .extension()
            .and_then(|part| part.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "snb" => Ok(Self::Snb),
            "snbx" => Ok(Self::Snbx),
            _ => bail!("output path must end in .snb or .snbx"),
        }
    }
}

pub fn absolute_target(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .context("output path must name a file or directory")?;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent
        .canonicalize()
        .with_context(|| format!("output parent {} must exist", parent.display()))?;
    Ok(parent.join(name))
}

pub fn check_new_directory(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => bail!("batch output requires a new directory: {}", path.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn check_target(path: &Path, bundle: bool, overwrite: bool) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                overwrite,
                "{} already exists (use --overwrite for a single output or report)",
                path.display()
            );
            ensure!(
                !meta.is_symlink(),
                "refusing to replace symbolic link {}",
                path.display()
            );
            if bundle {
                ensure!(
                    meta.is_dir() && path.join("document.json").is_file(),
                    "refusing to replace directory without a SpeedyNote manifest: {}",
                    path.display()
                );
            } else {
                ensure!(
                    meta.is_file(),
                    "refusing to replace non-file {}",
                    path.display()
                );
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub fn publish_file(staged: NamedTempFile, target: &Path, overwrite: bool) -> Result<()> {
    check_target(target, false, overwrite)?;
    if overwrite {
        staged.persist(target)?;
    } else {
        staged.persist_noclobber(target)?;
    }
    Ok(())
}

pub fn publish_directory(staged: &Path, target: &Path, overwrite_bundle: bool) -> Result<()> {
    check_target(target, overwrite_bundle, overwrite_bundle)?;
    if !overwrite_bundle || !target.exists() {
        return rename_directory(staged, target);
    }
    replace_directory(staged, target)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn replace_directory(staged: &Path, target: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    // The previous bundle remains intact in the staging directory until it is dropped.
    Ok(renameat_with(
        CWD,
        staged,
        CWD,
        target,
        RenameFlags::EXCHANGE,
    )?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn replace_directory(staged: &Path, target: &Path) -> Result<()> {
    let backup = target.with_file_name(format!(".caudex-previous-{}", std::process::id()));
    rename_directory(target, &backup)?;
    if let Err(error) = rename_directory(staged, target) {
        if let Err(restore) = rename_directory(&backup, target) {
            bail!(
                "{error:#}; failed to restore the previous bundle ({restore:#}); it remains at {}",
                backup.display()
            );
        }
        return Err(error);
    }
    if let Err(error) = fs::remove_dir_all(&backup) {
        eprintln!("Previous bundle remains at {} ({error})", backup.display());
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_directory(staged: &Path, target: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        staged,
        CWD,
        target,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(windows)]
fn rename_directory(staged: &Path, target: &Path) -> Result<()> {
    ensure!(!target.exists(), "{} already exists", target.display());
    // MoveFileEx does not replace existing directories on Windows.
    Ok(fs::rename(staged, target)?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn rename_directory(_staged: &Path, _target: &Path) -> Result<()> {
    bail!("atomic directory publication is unavailable on this platform")
}

pub struct FolderSink<'a>(pub &'a Path);

impl BundleSink for FolderSink<'_> {
    fn write(&mut self, path: &str, content: &mut dyn Read) -> Result<()> {
        let path = self.0.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create_new(path)?;
        io::copy(content, &mut file)?;
        Ok(())
    }
}

pub fn create_bundle(path: &Path, mode: Mode) -> Result<()> {
    fs::create_dir(path)?;
    fs::create_dir_all(path.join("assets/images"))?;
    let dirname = match mode {
        Mode::Edgeless => "tiles",
        Mode::Paged => "pages",
    };
    fs::create_dir(path.join(dirname))?;
    File::create_new(path.join(".snb_marker"))?;
    Ok(())
}

pub struct ZipSink<'a> {
    writer: ZipWriter<&'a mut File>,
    root: String,
}

impl<'a> ZipSink<'a> {
    pub fn new(file: &'a mut File, name: &str) -> Self {
        Self {
            writer: ZipWriter::new(file),
            root: format!("{}.snb", safe_name(name)),
        }
    }

    pub fn finish(self) -> Result<()> {
        self.writer.finish()?.sync_all()?;
        Ok(())
    }
}

impl BundleSink for ZipSink<'_> {
    fn write(&mut self, path: &str, content: &mut dyn Read) -> Result<()> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.writer
            .start_file(format!("{}/{}", self.root, path), options)?;
        io::copy(content, &mut self.writer)?;
        Ok(())
    }
}

pub struct InspectSink;

impl BundleSink for InspectSink {
    fn write(&mut self, _path: &str, _content: &mut dyn Read) -> Result<()> {
        Ok(())
    }
}
