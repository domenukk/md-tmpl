//! Canonicalized filesystem metadata stamps (`FileStamp`) for zero-footgun hot-reload caches.
//!
//! Combines `(modified_time, byte_len)` with Unix `(st_dev, st_ino)` so atomic editor saves
//! (`rename(tmp, target)`) of identical byte length within Linux's 1–4 ms coarse `mtime` tick
//! never return a stale cache hit.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Snapshot of a file or directory's identity and modification metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    /// Path that was inspected.
    pub path: PathBuf,
    /// Last modification timestamp (`None` on platforms whose filesystem lacks `mtime`).
    pub modified: Option<SystemTime>,
    /// File length in bytes.
    pub len: u64,
    /// Unix `(st_dev, st_ino)` pair detecting same-size atomic `rename()` replacements.
    #[cfg(unix)]
    pub dev_ino: (u64, u64),
}

/// Result of comparing a [`FileStamp`] against the live filesystem entry.
#[derive(Debug)]
pub enum StampStatus {
    /// Metadata matches the captured stamp (and the filesystem reports `mtime`).
    Fresh,
    /// Metadata changed on disk, or the platform does not report `mtime`.
    Stale,
    /// Inspecting the path failed (e.g., file was removed or became inaccessible).
    Error(io::Error),
}

impl FileStamp {
    /// Captures a [`FileStamp`] for `path` via a single `std::fs::metadata` syscall.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if `path` cannot be accessed.
    pub fn capture(path: impl AsRef<Path>) -> io::Result<Self> {
        let p = path.as_ref();
        let meta = fs::metadata(p)?;
        Ok(Self::from_metadata(p.to_path_buf(), &meta))
    }

    /// Constructs a [`FileStamp`] from an already-fetched [`fs::Metadata`].
    #[must_use]
    pub fn from_metadata(path: PathBuf, meta: &fs::Metadata) -> Self {
        let modified = match meta.modified() {
            Ok(ts) => Some(ts),
            Err(err) => {
                // Platforms such as WASI preview1 report `Unsupported` for `mtime`; disable fast path.
                let _kind = err.kind();
                None
            }
        };
        #[cfg(unix)]
        let dev_ino = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino())
        };
        Self {
            path,
            modified,
            len: meta.len(),
            #[cfg(unix)]
            dev_ino,
        }
    }

    /// Compares `self` against the live file on disk, preserving any [`io::Error`].
    #[must_use]
    pub fn status(&self) -> StampStatus {
        match Self::capture(&self.path) {
            Ok(curr) => {
                if self.modified.is_some() && curr == *self {
                    StampStatus::Fresh
                } else {
                    StampStatus::Stale
                }
            }
            Err(err) => StampStatus::Error(err),
        }
    }

    /// Returns `true` when `self` has a valid `mtime` and still matches the live file on disk.
    #[must_use]
    pub fn is_fresh(&self) -> bool {
        matches!(self.status(), StampStatus::Fresh)
    }
}

/// Returns `true` if every stamp in `stamps` is still fresh on disk.
#[must_use]
pub fn all_stamps_fresh(stamps: &[FileStamp]) -> bool {
    stamps.iter().all(FileStamp::is_fresh)
}

/// Recursively collects directory and matching-file [`FileStamp`]s under `dir`, skipping symlinks
/// and guarding against directory cycles via canonicalized paths.
///
/// # Errors
///
/// Returns [`io::Error`] if any directory or matching file cannot be read.
pub fn collect_tree_stamps<F>(
    dir: &Path,
    include_file: &mut F,
    dir_stamps: &mut Vec<FileStamp>,
    file_stamps: &mut Vec<FileStamp>,
) -> io::Result<()>
where
    F: FnMut(&str) -> bool,
{
    let mut visited = BTreeSet::new();
    collect_inner(dir, &mut visited, include_file, dir_stamps, file_stamps)
}

fn collect_inner<F>(
    dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
    include_file: &mut F,
    dir_stamps: &mut Vec<FileStamp>,
    file_stamps: &mut Vec<FileStamp>,
) -> io::Result<()>
where
    F: FnMut(&str) -> bool,
{
    let canon = fs::canonicalize(dir)?;
    if !visited.insert(canon.clone()) {
        return Ok(());
    }
    dir_stamps.push(FileStamp::capture(&canon)?);
    let mut children = Vec::new();
    for entry_res in fs::read_dir(&canon)? {
        let entry = entry_res?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        children.push((entry.path(), ft.is_dir()));
    }
    children.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (child, is_dir) in children {
        if is_dir {
            collect_inner(&child, visited, include_file, dir_stamps, file_stamps)?;
        } else if let Some(fname) = child.file_name().and_then(|s| s.to_str()) {
            if include_file(fname) {
                file_stamps.push(FileStamp::capture(&child)?);
            }
        }
    }
    Ok(())
}
