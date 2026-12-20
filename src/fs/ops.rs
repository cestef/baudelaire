//! The path-based operations: with `resolve`, the only code that names
//! `std::fs`, which the `#![expect]` below proves the crate-wide lint still
//! catches.

#![expect(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the facade's path operations are the ones that call `std::fs`"
)]

use std::path::{Path, PathBuf};

use crate::error::Op;
use crate::error::fs::FsError;

type Result<T> = std::result::Result<T, FsError>;

/// What `path` names once links are followed, or `None` when nothing is there
/// ([`FsError::absent`]); a path that cannot be looked at is an error.
fn inspect(path: &Path) -> Result<Option<std::fs::Metadata>> {
    present(std::fs::metadata(path).map_err(|e| FsError::new(Op::Inspect, path, e)))
}

/// Whether `path` names anything once links are followed.
pub fn exists(path: impl AsRef<Path>) -> Result<bool> {
    Ok(inspect(path.as_ref())?.is_some())
}

/// Whether `path` names a regular file once links are followed.
pub fn is_file(path: impl AsRef<Path>) -> Result<bool> {
    Ok(inspect(path.as_ref())?.is_some_and(|meta| meta.is_file()))
}

/// Whether `path` names a directory once links are followed.
pub fn is_dir(path: impl AsRef<Path>) -> Result<bool> {
    Ok(inspect(path.as_ref())?.is_some_and(|meta| meta.is_dir()))
}

/// Whether `path` is itself a symbolic link, wherever it points.
pub fn is_symlink(path: impl AsRef<Path>) -> Result<bool> {
    let path = path.as_ref();
    let meta =
        present(std::fs::symlink_metadata(path).map_err(|e| FsError::new(Op::Inspect, path, e)))?;
    Ok(meta.is_some_and(|meta| meta.file_type().is_symlink()))
}

/// A symbolic link at `link` pointing at `target`, for a test that builds one.
#[cfg(all(test, unix))]
pub fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> Result<()> {
    let link = link.as_ref();
    std::os::unix::fs::symlink(target, link).map_err(|e| FsError::new(Op::Write, link, e))
}

/// `None` when `result` failed because the path is not there
/// ([`FsError::absent`]), the one outcome a cache or optional file expects;
/// any other failure stays an error.
pub fn present<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.absent() => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn read_to_string(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref();
    std::fs::read_to_string(path).map_err(|e| FsError::new(Op::Read, path, e))
}

pub fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    std::fs::read(path).map_err(|e| FsError::new(Op::Read, path, e))
}

/// The file at `path`, open for reading, for a reader that needs only part of it.
pub fn open(path: impl AsRef<Path>) -> Result<std::fs::File> {
    let path = path.as_ref();
    std::fs::File::open(path).map_err(|e| FsError::new(Op::Read, path, e))
}

pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();
    std::fs::write(path, contents).map_err(|e| FsError::new(Op::Write, path, e))
}

/// Write bytes to a file, creating any missing parent directories first.
pub fn write_all(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    write(path, contents)
}

/// Write bytes beside the file and move them into place, so a reader of `path`
/// sees either nothing or the whole thing.
///
/// Each writer stages under a name of its own: two threads writing the same
/// path would otherwise rename the one staging file twice, and the second
/// rename would find it already gone.
///
/// A rename that fails takes the staging file with it; when that removal fails
/// too, both failures are kept.
pub fn write_atomic(
    path: impl AsRef<Path>,
    contents: impl AsRef<[u8]>,
) -> crate::error::Result<()> {
    static WRITER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    let path = path.as_ref();
    let mut staging = path.as_os_str().to_owned();
    staging.push(format!(
        ".{}.{}.staging",
        std::process::id(),
        WRITER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let staging = PathBuf::from(staging);
    write_all(&staging, contents)?;
    rename(&staging, path).map_err(|cause| match present(remove_file(&staging)) {
        Ok(_) => cause.into(),
        Err(undo) => crate::error::rollback::Unrestored::new(
            crate::error::rollback::Step::WriteFile,
            cause,
            undo,
        )
        .into(),
    })
}

pub fn remove_file(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    std::fs::remove_file(path).map_err(|e| FsError::new(Op::Remove, path, e))
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    std::fs::rename(from, to).map_err(|e| FsError::between(Op::Rename, from, to, e))
}

pub fn create_dir_all(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    std::fs::create_dir_all(path).map_err(|e| FsError::new(Op::CreateDir, path, e))
}

/// List a directory's immediate entries as paths, sorted by path.
///
/// The sort is load-bearing: the OS order differs between machines and would
/// otherwise reach feeds, listings and page fingerprints.
pub fn read_dir(path: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    let path = path.as_ref();
    let read = std::fs::read_dir(path).map_err(|e| FsError::new(Op::ReadDir, path, e))?;
    let mut entries = Vec::new();
    for entry in read {
        let entry = entry.map_err(|e| FsError::new(Op::ReadDir, path, e))?;
        entries.push(entry.path());
    }
    entries.sort();
    Ok(entries)
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    let from = from.as_ref();
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| FsError::new(Op::Copy, from, e))
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    std::fs::remove_dir_all(path).map_err(|e| FsError::new(Op::Remove, path, e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn read_dir_returns_entries_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for name in ["c.typ", "a.typ", "b.typ"] {
            super::write(dir.join(name), "").unwrap();
        }

        let entries = super::read_dir(dir).unwrap();
        let names: Vec<_> = entries
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        assert_eq!(names, ["a.typ", "b.typ", "c.typ"]);
    }

    #[test]
    fn present_tells_an_absent_path_from_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(
            super::present(super::read(tmp.path().join("absent")))
                .unwrap()
                .is_none()
        );
        assert!(super::present(super::read(tmp.path())).is_err());
        super::write(tmp.path().join("here"), "x").unwrap();
        assert_eq!(
            super::present(super::read(tmp.path().join("here"))).unwrap(),
            Some(b"x".to_vec())
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_probe_that_cannot_look_is_an_error_not_a_no() {
        let tmp = tempfile::tempdir().unwrap();
        let looped = tmp.path().join("loop");
        super::symlink(&looped, &looped).unwrap();

        assert!(super::exists(&looped).is_err());
        assert!(super::is_file(&looped).is_err());
        assert!(super::is_dir(&looped).is_err());
        assert!(!super::exists(tmp.path().join("absent")).unwrap());
        assert!(!super::exists(tmp.path().join("absent/below")).unwrap());
    }

    #[test]
    fn a_path_under_a_file_is_absent_not_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        super::write(tmp.path().join("file"), "x").unwrap();

        assert!(
            super::present(super::read(tmp.path().join("file/below")))
                .unwrap()
                .is_none()
        );
        assert!(!super::exists(tmp.path().join("file/below")).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn a_dangling_link_is_a_link_to_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("dangling");
        super::symlink(tmp.path().join("gone"), &link).unwrap();

        assert!(super::is_symlink(&link).unwrap());
        assert!(!super::exists(&link).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn a_path_that_cannot_be_resolved_is_an_error_not_its_spelling() {
        let tmp = tempfile::tempdir().unwrap();
        let looped = tmp.path().join("loop");
        super::symlink(&looped, &looped).unwrap();

        assert!(crate::fs::canonical(looped.join("below")).is_err());
        assert!(crate::fs::resolved(looped.join("below")).is_err());
    }

    #[test]
    fn error_names_the_path_and_operation() {
        let err = super::read_to_string("does/not/exist.typ").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("failed to read"), "{msg}");
        assert!(msg.contains("does/not/exist.typ"), "{msg}");
    }
}
