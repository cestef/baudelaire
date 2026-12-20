use std::path::{Path, PathBuf};

use crate::error::Op;
use crate::error::fs::FsError;

type Result<T> = std::result::Result<T, FsError>;

/// Whether `path` names a file, a directory or a link; an unreadable path answers no.
pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

/// Whether `path` names a regular file once links are followed; an unreadable path answers no.
pub fn is_file(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_file()
}

/// Whether `path` names a directory once links are followed; an unreadable path answers no.
pub fn is_dir(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_dir()
}

/// `None` when `result` failed because the path is not there, the one outcome a
/// cache or optional file expects; any other failure stays an error.
pub fn present<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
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
pub fn write_atomic(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<()> {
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
    rename(&staging, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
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
        let dir = std::env::temp_dir().join("baudelaire-read-dir-sorted");
        let _ = std::fs::remove_dir_all(&dir);
        super::create_dir_all(&dir).unwrap();
        for name in ["c.typ", "a.typ", "b.typ"] {
            super::write(dir.join(name), "").unwrap();
        }

        let entries = super::read_dir(&dir).unwrap();
        let names: Vec<_> = entries
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        assert_eq!(names, ["a.typ", "b.typ", "c.typ"]);

        let _ = std::fs::remove_dir_all(&dir);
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
    fn error_names_the_path_and_operation() {
        let err = super::read_to_string("does/not/exist.typ").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("failed to read"), "{msg}");
        assert!(msg.contains("does/not/exist.typ"), "{msg}");
    }
}
