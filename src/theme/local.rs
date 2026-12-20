//! A theme from a directory on this machine, and the reading of a theme
//! directory every fetching source reduces to once it has the bytes somewhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::install::Lock;
use super::source::{Fetched, Fetching, Origin, Source};
use crate::error::{Result, ThemeError};
use crate::fs::{self, Root};

/// A directory read as a theme.
pub struct Local;

impl Local {
    /// The prefixes that mean "a path" even when nothing is there yet, so a
    /// mistyped `./plume` is answered as a missing directory rather than as a
    /// spec no source recognises.
    const PREFIXES: [&'static str; 4] = ["./", "../", "/", "~/"];

    /// Read a directory as a theme: every file under it, keyed by its path
    /// relative to the root.
    ///
    /// A `.git` directory and a lock are left behind: the history is not the
    /// theme's files, and the lock is the other copy's record of what
    /// baudelaire wrote there.
    pub fn read(
        dir: &Path,
        name: String,
        about: Option<String>,
        origin: Origin,
    ) -> Result<Fetched> {
        let root = fs::present(Root::open(dir))?
            .ok_or_else(|| ThemeError::missing(&dir.display().to_string()))?;
        let files: BTreeMap<PathBuf, Vec<u8>> = root
            .beneath()
            .skipping(|dir| Ok(dir.file_name().is_some_and(|name| name == ".git")))
            .files()?
            .into_iter()
            .filter(|rel| rel != Path::new(Lock::FILE))
            .map(|rel| root.read(&rel).map(|bytes| (rel, bytes)))
            .collect::<std::result::Result<_, _>>()?;
        if files.is_empty() {
            return Err(ThemeError::empty(&dir.display().to_string()).into());
        }
        Ok(Fetched {
            name,
            about,
            origin,
            files,
        })
    }

    /// The name a directory's theme is known by: the directory's own name.
    pub fn names(path: &Path) -> Result<String> {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| ThemeError::unnamed(&path.display().to_string()).into())
    }

    /// `~` expanded, and the path made absolute, because the record it lands in
    /// is read from wherever the next run happens to be.
    fn resolve(spec: &str) -> Result<PathBuf> {
        Ok(crate::fs::plain(crate::fs::canonical(
            crate::fs::expanded(spec),
        )?))
    }
}

impl Source for Local {
    fn name(&self) -> &'static str {
        "path"
    }

    /// A spec that says it is a path, or one that is: an existing directory is
    /// claimed however it is spelled, so `themes/plume` works without a `./`.
    fn parse(&self, spec: &str) -> Result<Option<Origin>> {
        let looks = Self::PREFIXES.iter().any(|prefix| spec.starts_with(prefix));
        let path = Self::resolve(spec)?;
        Ok((looks || crate::fs::is_dir(&path)?).then_some(Origin::Path { path }))
    }

    fn owns(&self, origin: &Origin) -> bool {
        matches!(origin, Origin::Path { .. })
    }

    fn fetch(&self, origin: &Origin, _cx: &Fetching) -> Result<Fetched> {
        let Origin::Path { path } = origin else {
            return Err(ThemeError::unsupported(origin.label()).into());
        };
        Self::read(path, Self::names(path)?, None, origin.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_claimed_by_its_spelling_or_by_being_there() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("plume");
        crate::fs::create_dir_all(&dir).expect("mkdir");

        assert!(
            Local.parse("./nowhere").unwrap().is_some(),
            "a spelling is enough"
        );
        assert!(Local.parse(&dir.display().to_string()).unwrap().is_some());
        assert!(
            Local.parse("plume").unwrap().is_none(),
            "a bare word is a name"
        );
    }

    #[test]
    fn a_read_leaves_the_history_and_the_other_copy_s_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("plume");
        crate::fs::create_dir_all(dir.join(".git")).expect("mkdir");
        crate::fs::create_dir_all(dir.join("templates")).expect("mkdir");
        crate::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write");
        crate::fs::write(dir.join(Lock::FILE), "{}").expect("write");
        crate::fs::write(dir.join("templates/page.typ"), "#let page = 1\n").expect("write");
        crate::fs::write(dir.join("theme.kdl"), "lang \"fr\"\n").expect("write");

        let fetched = Local
            .fetch(&Origin::Path { path: dir }, &Fetching::default())
            .expect("read");
        let paths: Vec<String> = fetched
            .paths()
            .map(|rel| rel.display().to_string())
            .collect();
        assert_eq!(paths, ["templates/page.typ", "theme.kdl"]);
        assert_eq!(fetched.name, "plume");
    }

    #[test]
    fn an_empty_directory_is_not_a_theme() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("hollow");
        crate::fs::create_dir_all(&dir).expect("mkdir");
        assert!(
            Local
                .fetch(&Origin::Path { path: dir }, &Fetching::default())
                .is_err()
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_link_out_of_the_directory_is_not_read_into_the_theme() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("plume");
        crate::fs::create_dir_all(dir.join("static")).expect("mkdir");
        crate::fs::write(tmp.path().join("secret"), "s3cret").expect("write");
        crate::fs::write(dir.join("theme.kdl"), "lang \"fr\"\n").expect("write");
        crate::fs::symlink(tmp.path().join("secret"), dir.join("static/leak")).expect("link");
        crate::fs::symlink(tmp.path(), dir.join("up")).expect("link");

        let fetched = Local
            .fetch(&Origin::Path { path: dir }, &Fetching::default())
            .expect("read");

        let paths: Vec<String> = fetched
            .paths()
            .map(|rel| rel.display().to_string())
            .collect();
        assert_eq!(paths, ["theme.kdl"]);
    }
}
