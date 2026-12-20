use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{Root, Tree};
use crate::error::Result;

/// A predicate over directories (relative to the root) a walk must not enter.
type Skip<'a> = Box<dyn Fn(&Path) -> bool + 'a>;

/// A recursive walk of everything beneath a [`Root`], yielding paths relative to
/// it so the caller reads through the same handle the walk used.
///
/// A symlink that stays inside the root is followed. One that leaves it is not
/// part of what the tree holds and is omitted, so a caller that copies what it
/// finds cannot publish a file the site never wrote. Each directory is entered
/// at most once by its resolved path, so a link pointing at an ancestor ends
/// that branch instead of recursing forever.
pub struct Beneath<'a> {
    root: &'a Root,
    skip: Option<Skip<'a>>,
}

impl Root {
    pub fn beneath(&self) -> Beneath<'_> {
        Beneath {
            root: self,
            skip: None,
        }
    }
}

impl<'a> Beneath<'a> {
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
        let mut seen = BTreeSet::from([self.root.canonicalize("")?]);
        self.descend(Path::new(""), &mut seen, &mut tree)?;
        Ok(tree)
    }

    pub fn files(&self) -> Result<Vec<PathBuf>> {
        Ok(self.tree()?.files)
    }

    fn descend(&self, dir: &Path, seen: &mut BTreeSet<PathBuf>, tree: &mut Tree) -> Result<()> {
        for path in self.root.entries(dir)? {
            match self.root.metadata(&path) {
                Err(error) if error.escaped() => {}
                Ok(meta) if meta.is_dir() => {
                    if self.enters(&path, seen)? {
                        self.descend(&path, seen, tree)?;
                        tree.dirs.push(path);
                    }
                }
                _ => tree.files.push(path),
            }
        }
        Ok(())
    }

    fn enters(&self, dir: &Path, seen: &mut BTreeSet<PathBuf>) -> Result<bool> {
        if self.skip.as_ref().is_some_and(|skip| skip(dir)) {
            return Ok(false);
        }
        Ok(seen.insert(self.root.canonicalize(dir)?))
    }
}

#[cfg(test)]
mod tests;
