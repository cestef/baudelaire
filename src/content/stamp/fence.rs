//! Stamping a markdown page: the id goes first into the block between its fences.

use super::{Edit, Stamp};
use crate::content::Frontmatter;
use crate::content::markdown::{Dialect, Document};
use crate::error::{ContentError, Result};

impl Stamp<'_> {
    pub(super) fn fenced(&self) -> Result<Edit> {
        let named = self.path.display().to_string();
        let document = Document::split(self.text, &named)?;
        let ending = if self
            .text
            .get(..document.offset)
            .is_some_and(|head| head.ends_with("\r\n"))
        {
            "\r\n"
        } else {
            "\n"
        };
        let (dialect, edit) = match document.frontmatter {
            Some(_) => (
                document.dialect,
                Edit::insert(
                    document.offset,
                    format!(
                        "{}{ending}",
                        document.dialect.entry(Frontmatter::ID, self.uid)
                    ),
                ),
            ),
            None => (Dialect::Yaml, self.fenced_bare()),
        };
        self.confirm(dialect, &edit)?;
        Ok(edit)
    }

    /// A page with no frontmatter gets a YAML block, holding only the id.
    fn fenced_bare(&self) -> Edit {
        let dialect = Dialect::Yaml;
        let after_bom = if self.text.starts_with('\u{feff}') {
            '\u{feff}'.len_utf8()
        } else {
            0
        };
        Edit::insert(
            after_bom,
            format!(
                "{open}\n{}\n{open}\n\n",
                dialect.entry(Frontmatter::ID, self.uid),
                open = dialect.open()
            ),
        )
    }

    /// Read the edited page back in its own dialect: the block must still
    /// parse and now hold exactly this id.
    fn confirm(&self, dialect: Dialect, edit: &Edit) -> Result<()> {
        let edited = edit.apply(self.text);
        let named = self.path.display().to_string();
        let held = Document::split(&edited, &named)
            .and_then(|document| document.block(&named, &edited))
            .ok()
            .and_then(|block| {
                block
                    .dict
                    .get(Frontmatter::ID)
                    .ok()
                    .and_then(|value| match value {
                        typst::foundations::Value::Str(text) => text.as_str().parse().ok(),
                        _ => None,
                    })
            });
        if held == Some(self.uid) {
            return Ok(());
        }
        Err(ContentError::unstampable(
            self.path,
            self.text,
            None,
            &dialect.entry(Frontmatter::ID, self.uid),
        )
        .into())
    }
}
