//! What a build may read: the project paths typst is allowed to open.

use std::path::{Path, PathBuf};

use parking_lot::RwLock;
use typst::diag::{FileError, FileResult};
use typst::ecow::eco_format;
use typst::syntax::FileId;
use wax::{Glob, Program};

use crate::config::{Config, Scratch, Slashed};
use crate::error::Result;
use crate::fs::Walk;
use crate::theme::Theme;
use crate::world::module::Sources;

/// The project paths a build may read, from [`Config`] and the theme alone.
///
/// One list applies to every compile, since typst cannot tell a theme
/// template's `read()` from the site's own. A link inside a source tree that
/// leads elsewhere in the project is the author's own, so what it names is
/// admitted too; those are found when a path misses the list, so a link made
/// after the build began is seen.
#[derive(Debug)]
pub(crate) struct Allowed {
    root: PathBuf,
    roots: Vec<PathBuf>,
    trees: Vec<PathBuf>,
    /// The theme's directory, whose links the rescan never follows: they are
    /// the theme's, not the author's.
    theme: Option<PathBuf>,
    linked: RwLock<Vec<PathBuf>>,
    globs: Vec<Glob<'static>>,
}

impl Allowed {
    pub(crate) fn new(config: &Config, root: &Path, theme: Option<&Theme>) -> Result<Self> {
        let root = crate::fs::resolved(root);
        let trees: Vec<PathBuf> = config
            .paths
            .trees()
            .into_iter()
            .map(|(_, dir)| crate::fs::resolved(root.join(dir)))
            .collect();
        let mut roots: Vec<PathBuf> = trees
            .iter()
            .filter_map(|tree| Self::within(&root, tree))
            .collect();
        roots.push(Config::scratch(Scratch::Site));
        roots.push(PathBuf::from(Sources::prefix()));
        roots.extend(theme.map(|theme| PathBuf::from(theme.vpath())));
        let mut allowed = Self {
            theme: theme.map(|theme| root.join(theme.vpath())),
            root,
            roots,
            trees,
            linked: RwLock::new(Vec::new()),
            globs: config.paths.globs()?,
        };
        if let Some(path) = config.themed.iter().find(|path| !allowed.listed(path)) {
            return Err(crate::error::ThemeError::unread(path).into());
        }
        for path in config.sourced() {
            let real = crate::fs::resolved(allowed.root.join(path));
            allowed.roots.extend(Self::within(&allowed.root, &real));
        }
        Ok(allowed)
    }

    /// `path` as a project path, or `None` when it lies outside the project,
    /// where no file id can name it.
    fn within(root: &Path, path: &Path) -> Option<PathBuf> {
        path.strip_prefix(root).ok().map(Path::to_path_buf)
    }

    /// Whether the project file `id` names may be read, or the refusal that
    /// names it and the key that would admit it.
    pub(crate) fn admit(&self, id: FileId) -> FileResult<()> {
        self.permit(Path::new(id.vpath().get_without_slash()))
    }

    /// [`admit`](Self::admit) for a path relative to the project root, for a
    /// reader that has no file id.
    pub(crate) fn permit(&self, path: &Path) -> FileResult<()> {
        match self.admits(path) {
            Ok(true) => Ok(()),
            Ok(false) => Err(FileError::Other(Some(eco_format!(
                "`/{}` is not a file this build may read: list it in `paths {{ include }}`",
                Slashed(path)
            )))),
            Err(why) => Err(FileError::Other(Some(eco_format!("{why}")))),
        }
    }

    /// Whether the project path `path` may be read; an error is a failure to
    /// look for the author's links, never a refusal.
    pub(crate) fn admits(&self, path: &Path) -> Result<bool> {
        if self.listed(path) || self.reaches(path) {
            return Ok(true);
        }
        self.rescan()?;
        Ok(self.reaches(path))
    }

    fn listed(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| path.starts_with(root))
            || self.globs.iter().any(|glob| glob.is_match(path))
    }

    fn reaches(&self, path: &Path) -> bool {
        self.linked.read().iter().any(|root| path.starts_with(root))
    }

    /// Look again for links in the source trees, which an edit may have added.
    fn rescan(&self) -> Result<()> {
        *self.linked.write() = self.links()?;
        Ok(())
    }

    /// What each link in a source tree names, as a project path, for the links
    /// that stay in the project.
    fn links(&self) -> Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        for tree in self.trees.iter().filter(|tree| tree.is_dir()) {
            let walked = Walk::new(tree)
                .skipping(|dir| {
                    self.theme
                        .as_ref()
                        .is_some_and(|theme| dir.starts_with(theme))
                })
                .tree()?;
            for path in walked.dirs.iter().chain(&walked.files) {
                let linked = path
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.file_type().is_symlink());
                if linked {
                    found.extend(Self::within(&self.root, &crate::fs::canonical(path)));
                }
            }
        }
        Ok(found)
    }
}
