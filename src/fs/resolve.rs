#![expect(
    clippy::disallowed_methods,
    reason = "canonicalizing a path is the one `std::fs` call resolution makes"
)]

use std::path::{Path, PathBuf};

use crate::error::Op;
use crate::error::fs::FsError;

type Result<T> = std::result::Result<T, FsError>;

/// A leading `~` replaced by `home`, and any other path left alone.
///
/// `home` is [`std::env::home_dir`] at every call site but a test's; reading
/// `HOME` directly instead is what left a `~` literal on Windows, where the
/// variable is normally unset.
pub fn under_home(path: &Path, home: Option<PathBuf>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}

/// [`under_home`] against the running user's home directory.
pub fn expanded(path: impl AsRef<Path>) -> PathBuf {
    under_home(path.as_ref(), std::env::home_dir())
}

pub fn canonicalize(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    std::fs::canonicalize(path).map_err(|e| FsError::new(Op::Canonicalize, path, e))
}

/// The canonical path, or the lexical path unchanged when nothing is there
/// yet ([`FsError::absent`]); a path that cannot be resolved is an error.
pub fn canonical(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    Ok(crate::fs::present(canonicalize(path))?.unwrap_or_else(|| path.to_path_buf()))
}

/// `path` without the `\\?\` prefix Windows canonicalization adds.
///
/// Most tools cannot open a verbatim path. Unchanged off Windows, and for a
/// verbatim path that has no plain spelling.
pub fn plain(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    if !cfg!(windows) {
        return path.to_path_buf();
    }
    path.to_str()
        .and_then(unprefixed)
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

fn unprefixed(text: &str) -> Option<String> {
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{share}"));
    }
    let drive = text.strip_prefix(r"\\?\")?;
    let mut chars = drive.chars();
    let lettered = chars.next()?.is_ascii_alphabetic() && chars.next()? == ':';
    (lettered && matches!(chars.next(), None | Some('\\'))).then(|| drive.to_owned())
}

/// One spelling for a path whose file need not exist: the canonical form of its
/// deepest existing ancestor, with the components below it appended as written.
///
/// Unlike [`canonical`], this answers the same before and after the file
/// appears, so anything keyed on the path still matches itself.
pub fn resolved(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    if let Some(canonical) = crate::fs::present(canonicalize(path))? {
        return Ok(canonical);
    }
    Ok(match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => resolved(parent)?.join(name),
        _ => path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::unprefixed;

    #[test]
    fn a_verbatim_drive_loses_its_prefix() {
        assert_eq!(
            unprefixed(r"\\?\D:\git\site").as_deref(),
            Some(r"D:\git\site")
        );
        assert_eq!(unprefixed(r"\\?\D:").as_deref(), Some("D:"));
    }

    #[test]
    fn a_verbatim_share_becomes_a_unc_path() {
        assert_eq!(
            unprefixed(r"\\?\UNC\host\share\site").as_deref(),
            Some(r"\\host\share\site")
        );
    }

    #[test]
    fn a_path_that_needs_its_prefix_keeps_it() {
        for text in [r"D:\git", r"\\?\Volume{1234}\x", r"\\?\1:\x", "/home/x"] {
            assert_eq!(unprefixed(text), None, "{text}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn resolved_answers_the_same_before_and_after_a_file_appears() {
        let tmp = tempfile::tempdir().unwrap();
        let root = super::canonical(tmp.path()).unwrap();
        crate::fs::create_dir_all(root.join("real")).unwrap();
        crate::fs::symlink(root.join("real"), root.join("linked")).unwrap();
        let path = root.join("linked/a.typ");

        let before = super::resolved(&path).unwrap();
        crate::fs::write(root.join("real/a.typ"), "").unwrap();

        assert_eq!(before, root.join("real/a.typ"));
        assert_eq!(before, super::resolved(&path).unwrap());
        assert_eq!(
            super::resolved("no/such/dir/a.typ").unwrap(),
            Path::new("no/such/dir/a.typ")
        );
    }
}
