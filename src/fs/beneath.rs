use std::path::{Path, PathBuf};

use super::{Root, Tree};
use crate::error::Result;

/// A predicate over directories (relative to the root) a walk must not enter.
type Skip<'a> = Box<dyn Fn(&Path) -> Result<bool> + 'a>;

/// A recursive walk of everything beneath a [`Root`], yielding paths relative to
/// it so the caller reads through the same handle the walk used.
///
/// A symlink that stays inside the root is followed. One that leaves it is not
/// part of what the tree holds and is omitted, so a caller that copies what it
/// finds cannot publish a file the site never wrote. A directory whose resolved
/// path is already on the way down is not entered again, so a link pointing at
/// an ancestor ends that branch, while a link to a sibling is walked under both
/// names.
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
    /// the result entirely, contents included. A predicate that fails fails the walk.
    #[must_use]
    pub fn skipping(mut self, skip: impl Fn(&Path) -> Result<bool> + 'a) -> Self {
        self.skip = Some(Box::new(skip));
        self
    }

    /// Walk the tree, failing if any directory cannot be read.
    pub fn tree(&self) -> Result<Tree> {
        let mut tree = Tree::default();
        let mut above = vec![self.root.canonicalize("")?];
        self.descend(Path::new(""), &mut above, &mut tree)?;
        Ok(tree)
    }

    pub fn files(&self) -> Result<Vec<PathBuf>> {
        Ok(self.tree()?.files)
    }

    /// `above` holds the resolved paths of the directories being descended
    /// through; a dangling link is listed as a file, as the reader that opens it
    /// reports it better than the walk could, and a directory removed while the
    /// walk runs (a rebuild under `serve`) holds nothing.
    fn descend(&self, dir: &Path, above: &mut Vec<PathBuf>, tree: &mut Tree) -> Result<()> {
        let Some(entries) = super::present(self.root.entries(dir))? else {
            return Ok(());
        };
        for path in entries {
            match self.root.metadata(&path) {
                Err(error) if error.escaped() => {}
                Err(error) if !error.absent() => {
                    return Err(error.into());
                }
                Ok(meta) if meta.is_dir() => {
                    if let Some(skip) = &self.skip
                        && skip(&path)?
                    {
                        continue;
                    }
                    let Some(real) = super::present(self.root.canonicalize(&path))? else {
                        continue;
                    };
                    if above.contains(&real) {
                        continue;
                    }
                    above.push(real);
                    self.descend(&path, above, tree)?;
                    above.pop();
                    tree.dirs.push(path);
                }
                _ => tree.files.push(path),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
