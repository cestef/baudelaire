//! Where an entity was declared, and how to point at it, so an error type never
//! has to know that a roster is KDL and a profile is frontmatter.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use miette::{NamedSource, SourceSpan};

use crate::content::frontmatter::check::Step;
use crate::content::frontmatter::origin::Located;
use crate::error::Unread;
use crate::world::Project;

/// A file to render a snippet from and the span in it to underline, or why the
/// file could not be read again to show one.
#[derive(Default)]
pub struct Snippet {
    pub source: Option<NamedSource<String>>,
    pub span: Option<SourceSpan>,
    pub unread: Option<Unread>,
}

impl Snippet {
    /// The parts a diagnostic carries, paired so a variant is never given a
    /// span without its source.
    pub fn parts(
        self,
    ) -> (
        Option<NamedSource<String>>,
        Option<SourceSpan>,
        Option<Unread>,
    ) {
        let span = self.source.as_ref().and(self.span);
        (self.source, span, self.unread)
    }
}

/// Where an entity came from.
#[derive(Debug, Clone)]
pub enum Provenance {
    /// A profile page's frontmatter, re-read only if something needs to point
    /// inside it.
    Page { path: PathBuf },
    /// A KDL roster: a `data` file, or the `inline` block of the config, each
    /// keeping the text and spans it was read at.
    Roster {
        /// The source key, as config spells it.
        source: &'static str,
        /// The file it was read from.
        at: String,
        text: Arc<str>,
        /// Where the entity's own node sits.
        entity: SourceSpan,
        /// Where each of its fields sits.
        fields: BTreeMap<String, SourceSpan>,
    },
}

impl Provenance {
    /// The source that declared it, spelled as its config key.
    pub fn source(&self) -> &'static str {
        match self {
            Self::Page { .. } => crate::config::SourceConfig::PAGES,
            Self::Roster { source, .. } => source,
        }
    }

    /// The file it was written in.
    pub fn at(&self) -> String {
        match self {
            Self::Page { path } => path.display().to_string(),
            Self::Roster { at, .. } => at.clone(),
        }
    }

    /// The file and span to underline for the value `steps` names, falling back
    /// to the entity itself where the value has no place of its own. Empty for
    /// a frontmatter that no longer parses far enough to point into.
    pub(crate) fn snippet(&self, project: &Project, steps: &[Step]) -> Snippet {
        match self {
            Self::Page { path } => match Located::of(path, project) {
                Ok(Some(located)) => Snippet {
                    span: located.span(steps),
                    source: Some(
                        NamedSource::new(path.display().to_string(), located.text().to_owned())
                            .with_language("typst"),
                    ),
                    unread: None,
                },
                Ok(None) => Snippet::default(),
                Err(why) => Snippet {
                    unread: Some(Unread::new(why)),
                    ..Snippet::default()
                },
            },
            Self::Roster {
                at,
                text,
                entity,
                fields,
                ..
            } => Snippet {
                span: Some(match steps.first() {
                    Some(Step::Key(key)) => fields.get(key).copied().unwrap_or(*entity),
                    _ => *entity,
                }),
                source: Some(NamedSource::new(at, text.to_string()).with_language("kdl")),
                unread: None,
            },
        }
    }
}
