use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cap_std::ambient_authority;
use cap_std::fs::{Dir, Metadata, OpenOptions};

use crate::error::Op;
use crate::error::fs::FsError;

type Outcome<T> = std::result::Result<T, FsError>;

/// A directory opened once and then only addressed through, so a path handed to
/// it cannot reach outside it, whatever symlinks the tree holds or acquires.
///
/// Every method takes a path relative to the root. `path` is where the root was
/// opened from and only names it in diagnostics: nothing reopens by it.
/// [`Root::open`] and [`Root::create`] are the crate's only ambient opens.
#[derive(Debug)]
pub struct Root {
    dir: Dir,
    path: PathBuf,
}

impl Root {
    pub fn open(path: impl Into<PathBuf>) -> Outcome<Self> {
        let path = path.into();
        match Dir::open_ambient_dir(&path, ambient_authority()) {
            Ok(dir) => Ok(Self { dir, path }),
            Err(source) => Err(FsError::new(Op::Enter, path, source)),
        }
    }

    /// [`open`](Self::open) after creating the directory and its ancestors.
    pub fn create(path: impl Into<PathBuf>) -> Outcome<Self> {
        let path = path.into();
        Dir::create_ambient_dir_all(&path, ambient_authority())
            .map_err(|source| FsError::new(Op::CreateDir, &path, source))?;
        Self::open(path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The root's own diagnostic path joined with `rel`: for display, never to open.
    pub fn display(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.path.join(rel)
    }

    fn run<T>(&self, op: Op, rel: &Path, act: impl FnOnce(&Dir) -> io::Result<T>) -> Outcome<T> {
        act(&self.dir).map_err(|source| FsError::rooted(op, self.display(rel), source))
    }

    pub fn read(&self, rel: impl AsRef<Path>) -> Outcome<Vec<u8>> {
        let rel = rel.as_ref();
        self.run(Op::Read, rel, |dir| dir.read(rel))
    }

    pub fn read_to_string(&self, rel: impl AsRef<Path>) -> Outcome<String> {
        let rel = rel.as_ref();
        self.run(Op::Read, rel, |dir| dir.read_to_string(rel))
    }

    pub fn write(&self, rel: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::Write, rel, |dir| dir.write(rel, contents))
    }

    /// [`write`](Self::write), creating any missing parent directories first.
    pub fn write_all(&self, rel: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Outcome<()> {
        let rel = rel.as_ref();
        if let Some(parent) = rel.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            self.create_dir_all(parent)?;
        }
        self.write(rel, contents)
    }

    pub fn create_dir_all(&self, rel: impl AsRef<Path>) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::CreateDir, rel, |dir| dir.create_dir_all(rel))
    }

    pub fn remove_file(&self, rel: impl AsRef<Path>) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::Remove, rel, |dir| dir.remove_file(rel))
    }

    pub fn remove_dir(&self, rel: impl AsRef<Path>) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::Remove, rel, |dir| dir.remove_dir(rel))
    }

    /// Remove the directory at `rel` unless something is still inside it, it is
    /// a link, or it is already gone: each leaves the tree as asked, anything
    /// else is a failure.
    pub fn remove_empty_dir(&self, rel: impl AsRef<Path>) -> Outcome<()> {
        match self.remove_dir(rel) {
            Err(error) if error.absent() || error.kind() == io::ErrorKind::DirectoryNotEmpty => {
                Ok(())
            }
            other => other,
        }
    }

    pub fn remove_dir_all(&self, rel: impl AsRef<Path>) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::Remove, rel, |dir| dir.remove_dir_all(rel))
    }

    /// Move `from` to `to` under `target`, which may be this root.
    pub fn rename(
        &self,
        from: impl AsRef<Path>,
        target: &Self,
        to: impl AsRef<Path>,
    ) -> Outcome<()> {
        let (from, to) = (from.as_ref(), to.as_ref());
        self.dir.rename(from, &target.dir, to).map_err(|source| {
            FsError::rooted_between(Op::Rename, self.display(from), target.display(to), source)
        })
    }

    /// Copy the file `from` to `to` under `target`, which may be this root.
    pub fn copy(&self, from: impl AsRef<Path>, target: &Self, to: impl AsRef<Path>) -> Outcome<()> {
        let (from, to) = (from.as_ref(), to.as_ref());
        self.dir
            .copy(from, &target.dir, to)
            .map(|_| ())
            .map_err(|source| {
                FsError::rooted_between(Op::Copy, self.display(from), target.display(to), source)
            })
    }

    pub fn metadata(&self, rel: impl AsRef<Path>) -> Outcome<Metadata> {
        let rel = rel.as_ref();
        self.run(Op::Read, rel, |dir| dir.metadata(rel))
    }

    /// Metadata of `rel` itself, not of what a final symlink points at.
    pub fn symlink_metadata(&self, rel: impl AsRef<Path>) -> Outcome<Metadata> {
        let rel = rel.as_ref();
        self.run(Op::Read, rel, |dir| dir.symlink_metadata(rel))
    }

    /// The path `rel` names once its symlinks are resolved, relative to this
    /// root; `""` is the root itself.
    pub fn canonicalize(&self, rel: impl AsRef<Path>) -> Outcome<PathBuf> {
        let rel = rel.as_ref();
        let named = Some(rel).filter(|rel| !rel.as_os_str().is_empty());
        self.run(Op::Canonicalize, rel, |dir| {
            dir.canonicalize(named.unwrap_or_else(|| Path::new(".")))
        })
    }

    /// What is at `rel`, following links, or `None` when nothing is; a link
    /// out of the root is an error, as every other address through it is.
    fn inspect(&self, rel: impl AsRef<Path>) -> Outcome<Option<Metadata>> {
        let rel = rel.as_ref();
        super::present(self.run(Op::Inspect, rel, |dir| dir.metadata(rel)))
    }

    pub fn is_file(&self, rel: impl AsRef<Path>) -> Outcome<bool> {
        Ok(self.inspect(rel)?.is_some_and(|meta| meta.is_file()))
    }

    pub fn is_dir(&self, rel: impl AsRef<Path>) -> Outcome<bool> {
        Ok(self.inspect(rel)?.is_some_and(|meta| meta.is_dir()))
    }

    pub fn exists(&self, rel: impl AsRef<Path>) -> Outcome<bool> {
        Ok(self.inspect(rel)?.is_some())
    }

    /// The directory at `rel` as a root of its own, which cannot leave it.
    pub fn open_dir(&self, rel: impl AsRef<Path>) -> Outcome<Self> {
        let rel = rel.as_ref();
        self.run(Op::Enter, rel, |dir| dir.open_dir(rel))
            .map(|dir| Self {
                dir,
                path: self.display(rel),
            })
    }

    /// The entries of the directory at `rel` as paths relative to this root,
    /// sorted: the OS order differs between machines and would otherwise reach
    /// feeds, listings and page fingerprints.
    pub fn entries(&self, rel: impl AsRef<Path>) -> Outcome<Vec<PathBuf>> {
        let rel = rel.as_ref();
        let dir = Some(rel).filter(|rel| !rel.as_os_str().is_empty());
        let listing = self.run(Op::ReadDir, rel, |root| {
            root.read_dir(dir.unwrap_or_else(|| Path::new(".")))
        })?;
        let mut names = Vec::new();
        for entry in listing {
            let entry =
                entry.map_err(|source| FsError::rooted(Op::ReadDir, self.display(rel), source))?;
            names.push(rel.join(entry.file_name()));
        }
        names.sort();
        Ok(names)
    }

    /// Set the modification time of the file at `rel`, so a copy can be compared
    /// with its source by mtime.
    pub fn set_modified(&self, rel: impl AsRef<Path>, time: SystemTime) -> Outcome<()> {
        let rel = rel.as_ref();
        self.run(Op::Write, rel, |dir| {
            dir.open_with(rel, OpenOptions::new().write(true))?
                .into_std()
                .set_modified(time)
        })
    }
}

#[cfg(test)]
mod tests;
