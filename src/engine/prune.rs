//! Remove orphaned outputs from `dist`: files a previous build wrote that the
//! current one no longer produces. The asset subtree, which its pipeline
//! regenerates wholesale, and the build cache are exempt.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use wax::{Glob, Program};

use crate::error::{ContentError, Result};
use crate::fs::{self, Root};

/// Deletes files under `dist` that are not in the produced set. The [`Root`] is
/// the only thing bounding it: nothing is addressed but through it, so a link
/// inside `dist` cannot lead a delete elsewhere. That `dist` holds no source
/// tree is established once, by [`Paths::swallowed`](crate::config::Paths::swallowed).
pub struct Prune {
    dist: Root,
    /// Directory prefixes owned by another stage (the asset pipeline) or outside
    /// the build (the cache), relative to `dist` and resolved: never walked,
    /// never pruned.
    protected: Vec<PathBuf>,
    /// `prune { keep }`: globs, relative to `dist`, whose matches survive
    /// whether or not this build produced them. Files only; a directory holding
    /// one is left standing by the empty-directory sweep.
    spared: Vec<Glob<'static>>,
}

impl Prune {
    /// Prune `dist`, keeping the asset tree, the build cache and everything
    /// `keep` matches untouched.
    pub fn new(dist: Root, asset_dist: &Path, cache: &Path, keep: &[String]) -> Result<Self> {
        let mut protected = Vec::new();
        for path in [asset_dist, cache] {
            if let Some(rel) = Self::within(&dist, path)? {
                protected.push(Self::resolved(&dist, &rel)?);
            }
        }
        let spared = keep
            .iter()
            .map(|pattern| {
                Glob::new(pattern)
                    .map(Glob::into_owned)
                    .map_err(|e| ContentError::bad_glob("prune", pattern, e).into())
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            dist,
            protected,
            spared,
        })
    }

    /// Delete every file under `dist` that is not in `keep`, then drop any
    /// directory left empty (`dirs` comes back children-first, so a
    /// still-populated one simply errors and is ignored). Returns the number
    /// of files removed.
    /// An emptied directory that cannot be removed is warned about, the files
    /// it held being gone already.
    pub fn run(&self, keep: &[PathBuf], ui: &crate::ui::Ui) -> Result<usize> {
        if !self.owns(Path::new(""))? {
            return Ok(0);
        }
        let mut kept = BTreeSet::new();
        for path in keep {
            if let Some(rel) = Self::within(&self.dist, path)? {
                kept.insert(Self::resolved(&self.dist, &rel)?);
            }
        }
        let keep = kept;
        let tree = self
            .dist
            .beneath()
            .skipping(|dir| Ok(!self.owns(dir)?))
            .tree()?;
        let mut removed = 0;
        for file in &tree.files {
            if keep.contains(&Self::resolved(&self.dist, file)?) || self.spared(file) {
                continue;
            }
            if crate::fs::present(self.dist.remove_file(file))?.is_some() {
                removed += 1;
            }
        }
        let kept: Vec<_> = tree
            .dirs
            .iter()
            .filter_map(|dir| self.dist.remove_empty_dir(dir).err())
            .collect();
        if !kept.is_empty() {
            ui.warn(crate::error::warning::PruneKept { errors: kept });
        }
        Ok(removed)
    }

    /// `path` relative to `dist`, lexically when it is spelled under it and
    /// through canonicalization when it is spelled another way.
    fn within(dist: &Root, path: &Path) -> Result<Option<PathBuf>> {
        if let Ok(rel) = path.strip_prefix(dist.path()) {
            return Ok(Some(rel.to_path_buf()));
        }
        let base = fs::canonical(dist.path())?;
        Ok(fs::canonical(path)?
            .strip_prefix(base)
            .ok()
            .map(Path::to_path_buf))
    }

    /// `rel` with its symlinks resolved inside `dist`, or as written when it
    /// resolves to nothing: the one spelling a file has however a link names it.
    fn resolved(dist: &Root, rel: &Path) -> Result<PathBuf> {
        match dist.canonicalize(rel) {
            Ok(resolved) => Ok(resolved),
            Err(error) if error.escaped() || error.absent() => Ok(rel.to_path_buf()),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether `prune { keep }` claims this file, matched on its path relative
    /// to `dist`: the spelling the author wrote the glob in, and the only one
    /// stable across an absolute, relative or symlinked `dist`.
    fn spared(&self, rel: &Path) -> bool {
        self.spared.iter().any(|glob| glob.is_match(rel))
    }

    /// Whether the sweep may enter `dir`, a path relative to `dist`: it sits
    /// outside every protected subtree, links followed.
    fn owns(&self, dir: &Path) -> Result<bool> {
        let resolved = Self::resolved(&self.dist, dir)?;
        Ok(!self.protected.iter().any(|p| resolved.starts_with(p)))
    }
}

#[cfg(test)]
mod tests {
    use super::Prune;
    use crate::fs;
    use crate::fs::Root;
    use std::path::PathBuf;

    /// Build a `dist` tree from relative paths and return its root, with the
    /// tempdir guard that keeps it alive.
    fn dist(files: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("dist");
        for rel in files {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        (tmp, root)
    }

    #[test]
    fn removes_orphans_and_keeps_the_rest() {
        let (_g, root) = dist(&["a/index.html", "b/index.html"]);
        let keep = vec![root.join("a/index.html")];
        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &[],
        )
        .unwrap()
        .run(&keep, &crate::ui::Ui::new(crate::ui::Level::Silent))
        .unwrap();
        assert_eq!(removed, 1);
        assert!(crate::fs::exists(root.join("a/index.html")).unwrap());
        assert!(!crate::fs::exists(root.join("b/index.html")).unwrap());
        assert!(!crate::fs::exists(root.join("b")).unwrap());
    }

    #[test]
    fn leaves_the_asset_subtree_untouched() {
        let (_g, root) = dist(&["page/index.html", "assets/app.abc123.js"]);
        let keep = vec![root.join("page/index.html")];
        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &[],
        )
        .unwrap()
        .run(&keep, &crate::ui::Ui::new(crate::ui::Level::Silent))
        .unwrap();
        assert_eq!(removed, 0);
        assert!(crate::fs::exists(root.join("assets/app.abc123.js")).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn does_not_sweep_through_a_symlink_out_of_dist() {
        let (_g, root) = dist(&["a/index.html"]);
        let outside = root.parent().unwrap().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), b"x").unwrap();
        crate::fs::symlink(&outside, root.join("linked")).unwrap();

        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &[],
        )
        .unwrap()
        .run(
            &[root.join("a/index.html")],
            &crate::ui::Ui::new(crate::ui::Level::Silent),
        )
        .unwrap();

        assert_eq!(removed, 0);
        assert!(crate::fs::exists(outside.join("secret.txt")).unwrap());
    }

    #[test]
    fn spares_what_the_keep_globs_match() {
        let (_g, root) = dist(&["a/index.html", "themes/spleen/index.html", "stale.html"]);
        let keep = vec![root.join("a/index.html")];
        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &["themes/**".to_owned()],
        )
        .unwrap()
        .run(&keep, &crate::ui::Ui::new(crate::ui::Level::Silent))
        .unwrap();

        assert_eq!(removed, 1, "only the orphan outside the glob");
        assert!(crate::fs::exists(root.join("themes/spleen/index.html")).unwrap());
        assert!(crate::fs::exists(root.join("themes")).unwrap());
        assert!(!crate::fs::exists(root.join("stale.html")).unwrap());
    }

    #[test]
    fn a_keep_glob_matches_the_path_relative_to_dist() {
        let (_g, root) = dist(&["paper.pdf", "deep/other.pdf", "page.html"]);
        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &["*.pdf".to_owned()],
        )
        .unwrap()
        .run(
            &[root.join("page.html")],
            &crate::ui::Ui::new(crate::ui::Level::Silent),
        )
        .unwrap();

        assert_eq!(removed, 1);
        assert!(crate::fs::exists(root.join("paper.pdf")).unwrap());
        assert!(!crate::fs::exists(root.join("deep/other.pdf")).unwrap());
    }

    #[test]
    fn an_invalid_keep_glob_is_an_error() {
        let (_g, root) = dist(&["a.html"]);
        let built = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &["<//>".to_owned()],
        );
        assert!(built.is_err());
    }

    #[test]
    fn an_empty_keep_set_clears_everything_but_protected() {
        let (_g, root) = dist(&["x.html", "d/y.html", "assets/a.js"]);
        let removed = Prune::new(
            Root::open(&root).unwrap(),
            &root.join("assets"),
            &root.join(".cache"),
            &[],
        )
        .unwrap()
        .run(&[], &crate::ui::Ui::new(crate::ui::Level::Silent))
        .unwrap();
        assert_eq!(removed, 2);
        assert!(crate::fs::exists(root.join("assets/a.js")).unwrap());
        assert!(!crate::fs::exists(root.join("x.html")).unwrap());
        assert!(!crate::fs::exists(root.join("d")).unwrap());
    }
}
