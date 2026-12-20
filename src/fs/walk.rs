use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{canonical, read_dir};
use crate::error::Result;

/// A recursive walk of a directory tree by path, following a symlink wherever it goes.
///
/// For the unsealed project, whose files are read in place and whose links out
/// are the author's own; a tree holding files it does not own is walked through
/// a [`Root`](super::Root) with [`Beneath`](super::Beneath) instead. Each
/// directory is entered at most once by canonical path, so a link pointing at an
/// ancestor ends that branch instead of recursing forever. Yielded paths are
/// `root`-joined and never canonicalized, so they keep the caller's spelling.
pub struct Walk<'a> {
    root: &'a Path,
    skip: Option<Skip<'a>>,
}

/// A predicate over directories a walk must not enter: see [`Walk::skipping`].
type Skip<'a> = Box<dyn Fn(&Path) -> bool + 'a>;

#[derive(Debug, Default)]
pub struct Tree {
    /// Every file found, parents before children.
    pub files: Vec<PathBuf>,
    /// Every directory entered except the root, children before parents, so
    /// removing them in order drops a parent only after its contents.
    pub dirs: Vec<PathBuf>,
}

impl<'a> Walk<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root, skip: None }
    }

    /// Do not enter directories for which `skip` holds; they are absent from
    /// the result entirely, contents included.
    #[must_use]
    pub fn skipping(mut self, skip: impl Fn(&Path) -> bool + 'a) -> Self {
        self.skip = Some(Box::new(skip));
        self
    }

    /// Walk the tree, failing if any directory cannot be read.
    pub fn tree(&self) -> Result<Tree> {
        let mut tree = Tree::default();
        let mut seen = BTreeSet::from([canonical(self.root)]);
        self.descend(self.root, &mut seen, &mut tree)?;
        Ok(tree)
    }

    pub fn files(&self) -> Result<Vec<PathBuf>> {
        Ok(self.tree()?.files)
    }

    /// Every symbolic link in the tree, found without entering any, so a link
    /// to `/` costs one entry rather than a walk of the machine.
    pub fn links(&self) -> Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        self.gather(self.root, &mut found)?;
        Ok(found)
    }

    fn gather(&self, dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
        for path in read_dir(dir)? {
            if path.is_symlink() {
                found.push(path);
            } else if path.is_dir() && !self.skip.as_ref().is_some_and(|skip| skip(&path)) {
                self.gather(&path, found)?;
            }
        }
        Ok(())
    }

    fn descend(&self, dir: &Path, seen: &mut BTreeSet<PathBuf>, tree: &mut Tree) -> Result<()> {
        for path in read_dir(dir)? {
            if !path.is_dir() {
                tree.files.push(path);
            } else if self.enters(&path, seen) {
                self.descend(&path, seen, tree)?;
                tree.dirs.push(path);
            }
        }
        Ok(())
    }

    /// Whether to descend into `dir`: not skipped, and not already visited by
    /// canonical path.
    fn enters(&self, dir: &Path, seen: &mut BTreeSet<PathBuf>) -> bool {
        !self.skip.as_ref().is_some_and(|skip| skip(dir)) && seen.insert(canonical(dir))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::fs::{create_dir_all, write};

    #[test]
    #[cfg(unix)]
    fn walk_terminates_on_a_symlink_cycle() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("content");
        create_dir_all(root.join("posts")).unwrap();
        write(root.join("posts/a.typ"), "").unwrap();
        std::os::unix::fs::symlink(&root, root.join("posts/loop")).unwrap();

        let files = super::Walk::new(&root).files().unwrap();

        assert_eq!(files.len(), 1, "{files:?}");
        assert!(files[0].ends_with("posts/a.typ"), "{files:?}");
    }

    #[test]
    #[cfg(unix)]
    fn links_are_found_without_being_entered() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("content");
        create_dir_all(root.join("posts")).unwrap();
        std::os::unix::fs::symlink("/", root.join("posts/everything")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();

        let mut links = super::Walk::new(&root).links().unwrap();
        links.sort();

        assert_eq!(links, [root.join("loop"), root.join("posts/everything")]);
    }

    #[test]
    #[cfg(unix)]
    fn walk_follows_a_link_out_of_the_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        create_dir_all(&outside).unwrap();
        write(outside.join("secret"), "").unwrap();
        let root = tmp.path().join("static");
        create_dir_all(&root).unwrap();
        write(root.join("a.html"), "").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("dir")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), root.join("file")).unwrap();

        let files = super::Walk::new(&root).files().unwrap();

        assert_eq!(files.len(), 3, "{files:?}");
    }

    #[test]
    fn walk_omits_skipped_subtrees() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        create_dir_all(root.join("keep")).unwrap();
        create_dir_all(root.join("skip/nested")).unwrap();
        write(root.join("keep/a.html"), "").unwrap();
        write(root.join("skip/nested/b.html"), "").unwrap();

        let tree = super::Walk::new(root)
            .skipping(|dir: &Path| dir.ends_with("skip"))
            .tree()
            .unwrap();

        assert_eq!(tree.files, [root.join("keep/a.html")]);
        assert_eq!(tree.dirs, [root.join("keep")]);
    }

    #[test]
    fn walk_reports_directories_children_first() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        create_dir_all(root.join("a/b/c")).unwrap();

        let tree = super::Walk::new(root).tree().unwrap();

        assert_eq!(
            tree.dirs,
            [root.join("a/b/c"), root.join("a/b"), root.join("a")]
        );
    }
}
