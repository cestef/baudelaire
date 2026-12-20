//! What a page ships beside itself untouched: its `verbatim` frontmatter,
//! resolved against the page's own directory and the directory it is served
//! from.

use std::path::{Path, PathBuf};

use crate::content::{Collection, Page};
use crate::error::{ContentError, FsError, Result};
use crate::fs::{Contained, Root};

/// One `verbatim` entry of one page: the file or folder it names, and where its
/// copy lands under `dist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verbatim {
    pub source: PathBuf,
    pub output: PathBuf,
}

impl Verbatim {
    /// What `entry` names beside the page at `page`, or `None` when it names
    /// nothing there; a symlink out of the page's directory is an escape error.
    pub fn locate(page: &Path, entry: &str) -> std::result::Result<Option<PathBuf>, FsError> {
        let (Some(dir), Some(inside)) = (page.parent(), Contained::new(entry)) else {
            return Ok(None);
        };
        let Some(root) = crate::fs::present(Root::open(dir))? else {
            return Ok(None);
        };
        Ok(root.exists(inside.path())?.then(|| inside.under(dir)))
    }

    /// Every entry `page` declared, in the order it declared them.
    ///
    /// Frontmatter is checked when it is read, so this fails only for a file
    /// removed since a cached read of it.
    pub fn of(page: &Page) -> Result<Vec<Self>> {
        let served = page.output.parent().unwrap_or(&page.output);
        page.frontmatter
            .verbatim
            .iter()
            .map(|entry| {
                let source = Self::locate(&page.source, entry)?
                    .ok_or_else(|| ContentError::verbatim_missing(&page.source, "", None, entry))?;
                Ok(Self {
                    source,
                    output: served.join(entry),
                })
            })
            .collect()
    }

    /// Drop every page whose source sits inside another page's entry: a
    /// verbatim folder is shipped as it is, so a `.md` in it is a file and not a
    /// page.
    pub fn withhold(collections: &mut [Collection]) -> Result<()> {
        let mut shipped = Vec::new();
        for page in collections.iter().flat_map(|c| &c.pages) {
            shipped.extend(Self::of(page)?);
        }
        if shipped.is_empty() {
            return Ok(());
        }
        for collection in collections {
            collection.pages.retain(|page| {
                !shipped
                    .iter()
                    .any(|entry| page.source.starts_with(&entry.source))
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Verbatim;

    #[test]
    fn an_entry_is_found_beside_its_page() {
        let tmp = tempfile::tempdir().unwrap();
        crate::fs::write(tmp.path().join("post.typ"), "").unwrap();
        crate::fs::write(tmp.path().join("data.csv"), "").unwrap();

        let found = Verbatim::locate(&tmp.path().join("post.typ"), "data.csv").unwrap();

        assert_eq!(found, Some(tmp.path().join("data.csv")));
        assert_eq!(
            Verbatim::locate(&tmp.path().join("post.typ"), "gone").unwrap(),
            None
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_link_out_of_the_page_directory_is_an_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let page = tmp.path().join("site/post.typ");
        crate::fs::create_dir_all(tmp.path().join("site")).unwrap();
        crate::fs::write(&page, "").unwrap();
        crate::fs::write(tmp.path().join("secret"), "").unwrap();
        crate::fs::symlink(tmp.path().join("secret"), tmp.path().join("site/leak")).unwrap();
        crate::fs::symlink(tmp.path(), tmp.path().join("site/up")).unwrap();

        assert!(Verbatim::locate(&page, "leak").is_err_and(|e| e.escaped()));
        assert!(Verbatim::locate(&page, "up/secret").is_err_and(|e| e.escaped()));
    }
}
