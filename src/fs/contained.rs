use std::path::{Component, Path, PathBuf};

/// A relative path that cannot reach outside the tree it is joined to: at least
/// one component, every component an ordinary name.
///
/// The test is lexical, so these paths need not exist yet and a component that
/// happens to be a symlink out of the tree is judged by its name; a caller that
/// must refuse those has to canonicalize after joining.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contained<'a>(&'a Path);

impl<'a> Contained<'a> {
    /// The checked constructor: `None` for anything that could leave the tree,
    /// leaving the caller to report it with its own diagnostic.
    pub fn new<P: AsRef<Path> + ?Sized>(path: &'a P) -> Option<Self> {
        let path = path.as_ref();
        let mut named = false;
        for component in path.components() {
            match component {
                Component::Normal(_) => named = true,
                _ => return None,
            }
        }
        named.then_some(Self(path))
    }

    pub fn path(&self) -> &'a Path {
        self.0
    }

    /// This path resolved under `root`, which it is now known to stay inside.
    pub fn under(&self, root: impl AsRef<Path>) -> PathBuf {
        root.as_ref().join(self.0)
    }

    /// [`under`](Self::under), or `None` when an existing component resolves
    /// outside `root` or the last one is itself a symlink, so a write or a delete
    /// at the result cannot land anywhere else.
    pub fn under_real(&self, root: impl AsRef<Path>) -> Option<PathBuf> {
        let root = root.as_ref();
        let joined = root.join(self.0);
        if std::fs::symlink_metadata(&joined).is_ok_and(|meta| meta.is_symlink()) {
            return None;
        }
        let real = |path: &Path| {
            let nearest = path.ancestors().find(|ancestor| ancestor.exists())?;
            std::fs::canonicalize(nearest).ok()
        };
        real(&joined)?.starts_with(real(root)?).then_some(joined)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Contained;

    #[test]
    fn contained_accepts_an_ordinary_relative_path() {
        for path in ["x.svg", "themes/plume", "a/b/c.html", "a/./b"] {
            let rel = Contained::new(path).unwrap_or_else(|| panic!("{path} should be contained"));
            assert_eq!(rel.under("/site"), Path::new("/site").join(path));
        }
    }

    #[test]
    fn contained_rejects_anything_that_could_leave_the_tree() {
        for path in [
            "",
            ".",
            "..",
            "../x.svg",
            "a/../../x.svg",
            "./x.svg",
            "/",
            "/etc/passwd",
        ] {
            assert!(Contained::new(path).is_none(), "{path:?} should be refused");
        }
    }

    #[test]
    #[cfg(windows)]
    fn contained_rejects_a_drive_prefix() {
        for path in [r"C:\Windows", r"C:x", r"\\server\share"] {
            assert!(Contained::new(path).is_none(), "{path:?} should be refused");
        }
    }

    #[test]
    #[cfg(unix)]
    fn contained_judges_a_symlinked_component_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        let outside = tmp.path().join("outside");
        crate::fs::create_dir_all(&project).unwrap();
        crate::fs::create_dir_all(&outside).unwrap();
        crate::fs::write(outside.join("secret.svg"), "").unwrap();
        std::os::unix::fs::symlink(&outside, project.join("escape")).unwrap();

        let rel = Contained::new("escape/secret.svg").expect("lexically contained");

        assert_eq!(rel.under(&project), project.join("escape/secret.svg"));
        assert!(
            !crate::fs::canonical(rel.under(&project)).starts_with(crate::fs::canonical(&project))
        );
    }

    #[test]
    #[cfg(unix)]
    fn under_real_refuses_a_symlink_out_of_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("theme");
        let outside = tmp.path().join("outside");
        crate::fs::create_dir_all(&root).unwrap();
        crate::fs::create_dir_all(&outside).unwrap();
        crate::fs::write(outside.join("secret"), "").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), root.join("link")).unwrap();
        crate::fs::write(root.join("plain"), "").unwrap();

        let under = |rel: &str| Contained::new(rel).unwrap().under_real(&root);

        assert!(under("escape/secret").is_none());
        assert!(under("escape/new").is_none());
        assert!(under("link").is_none());
        assert_eq!(under("plain"), Some(root.join("plain")));
        assert_eq!(under("not/yet/there"), Some(root.join("not/yet/there")));
    }
}
