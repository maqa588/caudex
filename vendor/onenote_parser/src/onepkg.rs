//! Support for OneNote `.onepkg` package files.
//!
//! `.onepkg` is the bundle format produced by OneNote's "Export notebook"
//! feature. A package is a Microsoft cabinet (CAB) archive that contains a
//! single `.onetoc2` table-of-contents plus the `.one` section files that make
//! up the notebook.
//!
//! This module decompresses a package into memory and exposes its contents
//! through the [`FileSystem`](crate::FileSystem) abstraction so the rest of
//! the parser can consume them with no special-casing. The entry point is
//! [`Parser::parse_package`](crate::Parser::parse_package).
//!
//! Available only with the `onepkg` feature enabled.

use crate::FileSystem;
use crate::errors::{ErrorKind, Result};
use crate::fs::{FileSource, file_source::BytesSource};
use bytes::Bytes;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Error as IoError, ErrorKind as IoErrorKind, Read};
use std::sync::Arc;
use typed_path::{TypedPath, TypedPathBuf};

/// In-memory snapshot of the files contained in a `.onepkg` cabinet.
pub(crate) struct PackageStore {
    files: HashMap<TypedPathBuf, Bytes>,
    dirs: HashSet<TypedPathBuf>,
    toc_path: TypedPathBuf,
}

impl PackageStore {
    /// Decompress a `.onepkg` cabinet from raw bytes.
    pub(crate) fn from_bytes(data: &[u8]) -> Result<Self> {
        let mut cabinet =
            cab::Cabinet::new(Cursor::new(data)).map_err(|err| ErrorKind::MalformedPackage {
                message: format!("failed to read cabinet: {err}").into(),
            })?;

        const MAX_ENTRIES: usize = 2048;
        const MAX_EXPANDED: u64 = 192 * 1024 * 1024;
        let mut names = Vec::new();
        let mut expanded = 0u64;
        for entry in cabinet
            .folder_entries()
            .flat_map(|folder| folder.file_entries())
        {
            expanded += u64::from(entry.uncompressed_size());
            if names.len() >= MAX_ENTRIES || expanded > MAX_EXPANDED {
                return Err(ErrorKind::MalformedPackage {
                    message: "cabinet exceeds 2048 files or 192 MiB expanded size".into(),
                }
                .into());
            }
            names.push((entry.name().to_string(), entry.uncompressed_size()));
        }

        let mut files: HashMap<TypedPathBuf, Bytes> = HashMap::new();
        let mut dirs: HashSet<TypedPathBuf> = HashSet::new();
        let mut toc_path: Option<TypedPathBuf> = None;

        for (name, size) in names {
            let normalized = normalize_path(&name).ok_or_else(|| ErrorKind::MalformedPackage {
                message: format!("invalid cabinet path: {name}").into(),
            })?;
            if files.contains_key(&normalized) {
                return Err(ErrorKind::MalformedPackage {
                    message: format!("duplicate cabinet path: {name}").into(),
                }
                .into());
            }

            let reader = cabinet
                .read_file(&name)
                .map_err(|err| ErrorKind::MalformedPackage {
                    message: format!("failed to read cabinet entry {name}: {err}").into(),
                })?;
            let mut buf = Vec::new();
            reader.take(u64::from(size) + 1).read_to_end(&mut buf)?;
            if buf.len() as u64 != u64::from(size) {
                return Err(ErrorKind::MalformedPackage {
                    message: format!("unexpected cabinet entry size: {name}").into(),
                }
                .into());
            }

            for ancestor in normalized.ancestors().skip(1) {
                if ancestor.as_bytes().is_empty() {
                    continue;
                }
                dirs.insert(ancestor.to_path_buf());
            }

            if normalized.extension().is_some_and(|ext| ext == b"onetoc2") {
                let depth = normalized.components().count();
                let prefer = toc_path
                    .as_ref()
                    .map(|existing| depth < existing.components().count())
                    .unwrap_or(true);
                if prefer {
                    toc_path = Some(normalized.clone());
                }
            }

            files.insert(normalized, Bytes::from(buf));
        }

        let toc_path = toc_path.ok_or_else(|| ErrorKind::MalformedPackage {
            message: "package does not contain a .onetoc2 file".into(),
        })?;

        Ok(PackageStore {
            files,
            dirs,
            toc_path,
        })
    }

    pub(crate) fn toc_path(&self) -> TypedPath<'_> {
        self.toc_path.to_path()
    }
}

/// A read-only [`FileSystem`] view over an extracted [`PackageStore`].
#[derive(Clone, Copy)]
pub(crate) struct PackageFs<'a> {
    store: &'a PackageStore,
}

impl<'a> PackageFs<'a> {
    pub(crate) fn new(store: &'a PackageStore) -> Self {
        Self { store }
    }
}

impl FileSystem for PackageFs<'_> {
    fn is_directory(&self, path: TypedPath) -> std::io::Result<bool> {
        Ok(self.store.dirs.contains(&path.to_path_buf()))
    }

    fn read_dir(&self, path: TypedPath) -> std::io::Result<Vec<TypedPathBuf>> {
        let parent_is_root = path.as_bytes().is_empty();

        let matches = |child: TypedPath| -> bool {
            match (child.parent(), parent_is_root) {
                (Some(p), false) => p == path,
                (Some(p), true) => p.as_bytes().is_empty(),
                _ => false,
            }
        };

        let mut entries = Vec::new();
        for file_path in self.store.files.keys() {
            if matches(file_path.to_path()) {
                entries.push(file_path.clone());
            }
        }
        for dir_path in &self.store.dirs {
            if matches(dir_path.to_path()) {
                entries.push(dir_path.clone());
            }
        }
        Ok(entries)
    }

    fn read_file(&self, path: TypedPath) -> std::io::Result<Vec<u8>> {
        self.store
            .files
            .get(&path.to_path_buf())
            .map(|data| data.to_vec())
            .ok_or_else(|| {
                IoError::new(
                    IoErrorKind::NotFound,
                    format!("not found in package: {}", path.to_string_lossy()),
                )
            })
    }

    fn open_file(&self, path: TypedPath) -> std::io::Result<Arc<dyn FileSource>> {
        self.store
            .files
            .get(&path.to_path_buf())
            .cloned()
            .map(|bytes| Arc::new(BytesSource::new(bytes)) as Arc<dyn FileSource>)
            .ok_or_else(|| {
                IoError::new(
                    IoErrorKind::NotFound,
                    format!("not found in package: {}", path.to_string_lossy()),
                )
            })
    }

    fn write_file(&self, _path: TypedPath, _data: &[u8]) -> std::io::Result<()> {
        Err(IoError::new(
            IoErrorKind::Unsupported,
            "package file system is read-only",
        ))
    }

    fn stream_to_file(&self, _path: TypedPath, _reader: &mut dyn Read) -> std::io::Result<()> {
        Err(IoError::new(
            IoErrorKind::Unsupported,
            "package file system is read-only",
        ))
    }

    fn make_dir(&self, _path: TypedPath) -> std::io::Result<()> {
        Err(IoError::new(
            IoErrorKind::Unsupported,
            "package file system is read-only",
        ))
    }

    fn canonicalize(&self, path: TypedPath) -> std::result::Result<TypedPathBuf, IoError> {
        // PackageFs has no symlinks and no devices; `PackageFs::from_bytes` already normalised
        // every key via `normalize_path`. Lexical identity is canonical here.
        Ok(path.to_path_buf())
    }

    fn exists(&self, path: TypedPath) -> std::io::Result<bool> {
        let buf = path.to_path_buf();
        Ok(self.store.files.contains_key(&buf) || self.store.dirs.contains(&buf))
    }
}

/// Convert a Windows CAB entry name into a relative, host-independent path.
fn normalize_path(name: &str) -> Option<TypedPathBuf> {
    if name.len() > 4096 || name.starts_with(['/', '\\']) || name.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            _ if part.chars().any(char::is_control) => return None,
            _ => parts.push(part),
        }
    }
    if parts.is_empty() || parts.len() > 64 {
        return None;
    }
    Some(TypedPathBuf::from_unix(parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_cab_paths() {
        assert_eq!(
            normalize_path("a\\b/c.one"),
            Some(TypedPathBuf::from_unix("a/b/c.one"))
        );
        for bad in ["", "/a", "C:a", "../b.one", "a/../b.one"] {
            assert_eq!(normalize_path(bad), None);
        }
    }
}
