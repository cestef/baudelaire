//! What an asset compiler may read: the theme's assets through the theme's root,
//! and the project through the same list a typst `read()` is held to.

#[cfg(feature = "sass")]
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use crate::config::{Config, Slashed};
use crate::error::{AssetError, Result};
use crate::fs::{self, Root};
use crate::theme::Theme;
use crate::world::allowed::Allowed;

/// A directory a compiler reads through, and the names its paths may be spelled
/// under: the resolver hands back a real path where a stylesheet wrote a link.
#[derive(Debug)]
struct Anchor {
    root: Arc<Root>,
    names: Vec<PathBuf>,
}

impl Anchor {
    fn new(root: Arc<Root>) -> Self {
        let mut names: Vec<PathBuf> = [
            Confine::lexical(root.path()),
            Some(fs::plain(fs::canonical(root.path()))),
        ]
        .into_iter()
        .flatten()
        .collect();
        names.dedup();
        Self { root, names }
    }

    /// `path` relative to this directory, when it lies under it.
    fn within(&self, path: &Path) -> Option<PathBuf> {
        self.names
            .iter()
            .find_map(|name| path.strip_prefix(name).ok())
            .map(Path::to_path_buf)
    }
}

/// Where a path a compiler asked for leads.
pub(super) enum Place<'a> {
    /// A file the build may read, and the root and relative path to read it by.
    Open(&'a Root, PathBuf),
    /// A project path the site did not list.
    Unlisted(PathBuf),
    /// Neither the theme's assets nor the project.
    Outside,
}

/// The last path a compiler was refused, which one that swallows a hook's
/// message is asked for afterwards.
#[derive(Debug, Default)]
pub(super) struct Refused(Mutex<Option<PathBuf>>);

impl Refused {
    fn note(&self, path: &Path) {
        *self.0.lock() = Some(path.to_path_buf());
    }

    /// The path refused since the last call, if any.
    pub(super) fn take(&self) -> Option<PathBuf> {
        self.0.lock().take()
    }

    /// Forget any refusal, so the next run reports only its own.
    pub(super) fn clear(&self) {
        *self.0.lock() = None;
    }
}

/// The files an import may name: the theme's assets, read through the theme's
/// root, and the project paths [`Allowed`] admits, never the rest of the machine.
#[derive(Debug)]
pub(super) struct Confine {
    theme: Option<Anchor>,
    project: Anchor,
    allowed: Allowed,
}

impl Confine {
    pub(super) fn new(
        config: &Config,
        theme: Option<&Theme>,
        assets: Option<Arc<Root>>,
    ) -> Result<Self> {
        let project = Arc::new(Root::open(&config.root)?);
        let allowed = Allowed::new(config, &fs::canonical(&config.root), theme)?;
        Ok(Self {
            theme: assets.map(Anchor::new),
            project: Anchor::new(project),
            allowed,
        })
    }

    /// `path` made absolute with its `.` and `..` folded in, without asking the
    /// disk, or `None` when it cannot be made absolute.
    fn lexical(path: &Path) -> Option<PathBuf> {
        let mut folded = PathBuf::new();
        for component in std::path::absolute(path).ok()?.components() {
            match component {
                Component::ParentDir => {
                    folded.pop();
                }
                Component::CurDir => {}
                other => folded.push(other),
            }
        }
        Some(folded)
    }

    /// Where `path` leads; an error is a failure to look for the author's links
    /// in the project, never a refusal.
    pub(super) fn place(&self, path: &Path) -> Result<Place<'_>> {
        let Some(path) = Self::lexical(path) else {
            return Ok(Place::Outside);
        };
        if let Some((anchor, rel)) = self
            .theme
            .as_ref()
            .and_then(|anchor| anchor.within(&path).map(|rel| (anchor, rel)))
        {
            return Ok(Place::Open(&anchor.root, rel));
        }
        Ok(match self.project.within(&path) {
            Some(rel) if self.allowed.admits(&rel)? => Place::Open(&self.project.root, rel),
            Some(rel) => Place::Unlisted(rel),
            None => Place::Outside,
        })
    }

    /// Whether `path` is a file this build may read. A project file that exists
    /// but is not listed is noted in `refused`, so the compiler's own "not found"
    /// can say why.
    ///
    /// The compiler asks a yes-or-no question here, so a failure to look is
    /// `false`; the same walk fails the build's own discovery of that tree.
    #[cfg(feature = "sass")]
    pub(super) fn is_file(&self, path: &Path, refused: &Refused) -> bool {
        match self.place(path) {
            Ok(Place::Open(root, rel)) => root.is_file(rel),
            Ok(Place::Unlisted(rel)) => {
                if self.project.root.exists(rel) {
                    refused.note(path);
                }
                false
            }
            Ok(Place::Outside) | Err(_) => false,
        }
    }

    /// [`is_file`](Self::is_file) for a directory, under the same contract.
    #[cfg(feature = "sass")]
    pub(super) fn is_dir(&self, path: &Path) -> bool {
        matches!(self.place(path), Ok(Place::Open(root, rel)) if root.is_dir(&rel))
    }

    /// The real path of the file `path` names, when it is one this build may
    /// read: the compiler resolves a sheet's own imports against it, so a linked
    /// sheet imports from beside its target, and two spellings are one module.
    #[cfg(feature = "sass")]
    pub(super) fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        match self.place(path).map_err(io::Error::other)? {
            Place::Open(root, rel) => {
                let target = root
                    .canonicalize(&rel)
                    .map_err(crate::error::FsError::into_source)?;
                Ok(fs::plain(fs::canonical(root.path())).join(target))
            }
            Place::Unlisted(_) | Place::Outside => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// The bytes of `path`, or the refusal, noted in `refused`.
    pub(super) fn read(&self, path: &Path, refused: &Refused) -> Result<Vec<u8>> {
        match self.place(path)? {
            Place::Open(root, rel) => Ok(root.read(rel)?),
            Place::Unlisted(rel) => {
                refused.note(path);
                Err(AssetError::outside(Slashed(&rel)).into())
            }
            Place::Outside => {
                refused.note(path);
                Err(AssetError::outside(path.display()).into())
            }
        }
    }
}

#[cfg(test)]
mod tests;
