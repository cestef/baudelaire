//! Writing a page's id into the frontmatter it already has, edited structurally.
//!
//! The result is an [`Edit`] rather than a rewritten file, so a caller sees
//! exactly what changes and everything else stays byte for byte.

mod literal;

#[cfg(feature = "markdown")]
mod fence;

use std::ops::Range;
use std::path::Path;

#[cfg(feature = "markdown")]
use crate::config::Config;
use crate::content::{Data, Frontmatter, Uid};
use crate::error::Result;

/// One replacement in a page's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    range: Range<usize>,
    text: String,
}

impl Edit {
    fn insert(at: usize, text: String) -> Self {
        Self {
            range: at..at,
            text,
        }
    }

    fn replace(range: Range<usize>, text: String) -> Self {
        Self { range, text }
    }

    /// `source` with this edit made.
    pub fn apply(&self, source: &str) -> String {
        let mut out = String::with_capacity(source.len() + self.text.len());
        out.push_str(&source[..self.range.start]);
        out.push_str(&self.text);
        out.push_str(&source[self.range.end..]);
        out
    }
}

/// A page's id, and the page it is to be written into.
pub struct Stamp<'a> {
    path: &'a Path,
    text: &'a str,
    data: &'a Data,
    uid: Uid,
}

impl<'a> Stamp<'a> {
    pub fn new(path: &'a Path, text: &'a str, data: &'a Data, uid: Uid) -> Self {
        Self {
            path,
            text,
            data,
            uid,
        }
    }

    /// The edit that gives the page its id as the first entry of its
    /// frontmatter, or a refusal when that frontmatter is not a literal.
    ///
    /// The edited page is read back before the edit is returned, so an edit
    /// that did not take is a refusal rather than a corrupted page.
    pub fn edit(&self) -> Result<Edit> {
        #[cfg(feature = "markdown")]
        if Config::has_ext(self.path, Config::MARKDOWN) {
            return self.fenced();
        }
        self.literal()
    }

    /// Where a new frontmatter goes: after a byte-order mark, which the build
    /// strips only when it opens the file.
    fn top(&self) -> usize {
        if self.text.starts_with('\u{feff}') {
            '\u{feff}'.len_utf8()
        } else {
            0
        }
    }

    /// The line the author writes by hand where this cannot be done for them.
    fn entry(&self) -> String {
        let uid = crate::codegen::Value::str(self.uid.to_string());
        format!("{}: {},", Frontmatter::ID, crate::codegen::Typst(&uid))
    }
}

#[cfg(test)]
mod tests;
