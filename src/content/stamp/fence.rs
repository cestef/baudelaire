//! Stamping a markdown page: the id goes first into the block between its fences.

use super::{Edit, Stamp};
use crate::content::markdown::{Dialect, Document};
use crate::content::{Frontmatter, Uid};
use crate::error::{ContentError, Refusal, Result};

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
        Edit::insert(
            self.top(),
            format!(
                "{open}\n{}\n{open}\n\n",
                dialect.entry(Frontmatter::ID, self.uid),
                open = dialect.open()
            ),
        )
    }

    /// Read the edited page back in its own dialect: the block must still
    /// parse, its parser's complaint carried when it does not, and now hold
    /// exactly this id.
    fn confirm(&self, dialect: Dialect, edit: &Edit) -> Result<()> {
        let edited = edit.apply(self.text);
        let named = self.path.display().to_string();
        let refuse = |why, cause| -> crate::error::BaudelaireErrorKind {
            ContentError::unstampable(
                self.path,
                self.text,
                None,
                &dialect.entry(Frontmatter::ID, self.uid),
                why,
                cause,
            )
            .into()
        };
        let block = Document::split(&edited, &named)
            .and_then(|document| document.block(&named, &edited))
            .map_err(|cause| refuse(Refusal::Unparsed, Some(cause)))?;
        let held = match block.dict.get(Frontmatter::ID) {
            Ok(typst::foundations::Value::Str(text)) => text.as_str().parse::<Uid>().ok(),
            Ok(_) | Err(_) => None,
        };
        if held == Some(self.uid) {
            return Ok(());
        }
        Err(refuse(Refusal::Unheld, None))
    }
}
