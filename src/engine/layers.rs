//! Stacked source directories: a theme's `templates/`, `assets/` and `static/`
//! under the project's own, where the project's file always wins.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::Result;
use crate::fs;
use crate::theme::Part;

/// One file resolved through the stack: where it lives, and the relative path
/// it is known by, which is carried because with more than one root there is no
/// single prefix to strip.
#[derive(Debug, Clone)]
pub(super) struct Layered {
    /// Path relative to whichever root this file came from: its identity in the
    /// output, the asset map, and every URL derived from it.
    pub rel: PathBuf,
    /// The layer's root, so a reader goes through the handle the walk used.
    pub root: Arc<fs::Root>,
}

impl Layered {
    /// Where the file is, for a compiler that takes a path and for diagnostics:
    /// never to open, which is the root's job.
    #[cfg(any(feature = "css", feature = "js"))]
    pub(super) fn display(&self) -> PathBuf {
        self.root.display(&self.rel)
    }
}

/// An ordered stack of source directories, later ones overriding earlier, each
/// opened once so every reader goes through the handle the walk used.
pub(super) struct Layers {
    layers: Vec<Layer>,
    #[cfg(any(feature = "js", feature = "sass"))]
    theme: Option<Arc<fs::Root>>,
}

/// One directory of the stack: where it is, and its root when it is there.
struct Layer {
    #[cfg(feature = "sass")]
    display: PathBuf,
    root: Option<Arc<fs::Root>>,
}

impl Layer {
    /// A directory of the project: absent is not an error.
    fn project(dir: &Path) -> Result<Self> {
        let root = match fs::Root::open(dir) {
            Ok(root) => Some(Arc::new(root)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            #[cfg(feature = "sass")]
            display: dir.to_path_buf(),
            root,
        })
    }

    /// A theme's directory: absent, or a link leading out of the theme, is not
    /// an error.
    fn theme(part: &Part) -> Result<Self> {
        Ok(Self {
            #[cfg(feature = "sass")]
            display: part.path(),
            root: part.open()?.map(Arc::new),
        })
    }
}

impl Layers {
    /// A theme's directory (when there is one) beneath the project's, so the
    /// project's file at a given relative path always wins.
    pub(super) fn new(theme: Option<&Part>, project: &Path) -> Result<Self> {
        let theme = theme.map(Layer::theme).transpose()?;
        Ok(Self {
            #[cfg(any(feature = "js", feature = "sass"))]
            theme: theme.as_ref().and_then(|layer| layer.root.clone()),
            layers: theme
                .into_iter()
                .chain([Layer::project(project)?])
                .collect(),
        })
    }

    /// The stack as a search path, the strongest root first, which is the
    /// reverse of the stack's own order: the Sass compiler resolves a `@use` by
    /// searching directories rather than by overwriting.
    #[cfg(feature = "sass")]
    pub(super) fn search(&self) -> Vec<PathBuf> {
        self.layers
            .iter()
            .rev()
            .map(|layer| layer.display.clone())
            .collect()
    }

    /// The theme's directory, when the stack has one and it is there.
    #[cfg(any(feature = "js", feature = "sass"))]
    pub(super) fn theme(&self) -> Option<Arc<fs::Root>> {
        self.theme.clone()
    }

    /// Every file across the stack, keyed by relative path, ordered by that
    /// path so a build is deterministic whatever order the filesystem walks in.
    ///
    /// A missing directory is not an error: both the theme's and the project's
    /// are optional, and a site with neither simply has no files here.
    pub(super) fn files(&self) -> Result<Vec<Layered>> {
        let mut found: BTreeMap<PathBuf, Layered> = BTreeMap::new();
        for layer in &self.layers {
            let Some(root) = &layer.root else {
                continue;
            };
            for rel in root.beneath().files()? {
                let root = Arc::clone(root);
                found.insert(rel.clone(), Layered { rel, root });
            }
        }
        Ok(found.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a tree of `(relative path, contents)` under a fresh directory.
    fn tree(dir: &Path, files: &[&str]) {
        for rel in files {
            let path = dir.join(rel);
            crate::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            crate::fs::write(&path, rel).expect("write");
        }
    }

    #[test]
    fn the_project_overrides_the_theme_file_by_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (theme, project) = (tmp.path().join("theme"), tmp.path().join("project"));
        tree(
            &theme.join("assets"),
            &["a.css", "shared.css", "deep/x.css"],
        );
        tree(&project, &["shared.css", "b.css"]);
        let part = Part::new(Arc::new(fs::Root::open(&theme).expect("open")), "assets");

        let files = Layers::new(Some(&part), &project)
            .expect("layers")
            .files()
            .expect("files");
        let by_rel: BTreeMap<_, _> = files
            .iter()
            .map(|f| (f.rel.to_string_lossy().into_owned(), f.root.display(&f.rel)))
            .collect();

        assert_eq!(by_rel.len(), 4, "{by_rel:?}");
        assert_eq!(by_rel["a.css"], theme.join("assets/a.css"));
        assert_eq!(by_rel["deep/x.css"], theme.join("assets/deep/x.css"));
        assert_eq!(by_rel["shared.css"], project.join("shared.css"));
        assert_eq!(by_rel["b.css"], project.join("b.css"));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_replaced_by_a_link_out_after_the_walk_is_not_read() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let project = tmp.path().join("project");
        tree(&project, &["a.png"]);
        crate::fs::write(tmp.path().join("secret"), "SECRET").expect("write");
        let files = Layers::new(None, &project)
            .expect("layers")
            .files()
            .expect("files");
        crate::fs::remove_file(project.join("a.png")).expect("remove");
        std::os::unix::fs::symlink(tmp.path().join("secret"), project.join("a.png")).expect("link");

        let read = files[0].root.read(&files[0].rel);

        assert!(read.is_err_and(|error| error.escaped()));
    }

    #[test]
    fn a_stack_without_a_theme_is_just_the_project() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let project = tmp.path().join("project");
        tree(&project, &["a.css"]);

        let files = Layers::new(None, &project)
            .expect("layers")
            .files()
            .expect("files");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel, Path::new("a.css"));
    }

    #[test]
    fn missing_directories_are_not_errors() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let part = Part::new(Arc::new(fs::Root::open(tmp.path()).expect("open")), "nope");
        let layers = Layers::new(Some(&part), &tmp.path().join("gone")).expect("layers");
        assert!(layers.files().expect("files").is_empty());
    }
}
