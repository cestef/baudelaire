//! Stamping a typst page: the id goes first into the dict literal `frontmatter` is bound to.

use typst::syntax::Source;
use typst::syntax::ast::{AstNode, DictItem, Expr, LetBinding};

use super::{Edit, Stamp};
use crate::content::{Data, Frontmatter, Origin};
use crate::error::{ContentError, Refusal, Result};

impl Stamp<'_> {
    pub(super) fn literal(&self) -> Result<Edit> {
        let source = Source::detached(self.text);
        let edit = match Origin::binding(source.root()) {
            None if matches!(self.data, Data::Empty) => self.bare(),
            None => return Err(self.refuse(&source, None, Refusal::Computed)),
            Some(binding) => match binding.init() {
                Some(Expr::Dict(dict)) => {
                    let range = source
                        .find(dict.span())
                        .map(|node| node.range())
                        .ok_or_else(|| self.refuse(&source, None, Refusal::Unheld))?;
                    self.within(&source, dict, range)?
                }
                _ => {
                    return Err(self.refuse(
                        &source,
                        Some(binding.to_untyped()),
                        Refusal::Computed,
                    ));
                }
            },
        };
        self.reread(&source, &edit)?;
        Ok(edit)
    }

    /// A page with no frontmatter at all gets one, holding only the id.
    fn bare(&self) -> Edit {
        Edit::insert(
            self.top(),
            format!("#let {} = ({})\n\n", Frontmatter::EXPORT, self.entry()),
        )
    }

    fn within(
        &self,
        source: &Source,
        dict: typst::syntax::ast::Dict<'_>,
        range: std::ops::Range<usize>,
    ) -> Result<Edit> {
        let Some(first) = dict.items().next() else {
            return Ok(Edit::replace(range, format!("({})", self.entry())));
        };
        let first = source
            .find(first.span())
            .map(|node| node.range().start)
            .ok_or_else(|| self.refuse(source, None, Refusal::Unheld))?;
        let opened = range.start + '('.len_utf8();
        let text = source.text();
        let slice = |range: std::ops::Range<usize>| {
            text.get(range)
                .ok_or_else(|| self.refuse(source, None, Refusal::Unheld))
        };
        let between = slice(opened..first)?;
        let Some(newline) = between.find('\n') else {
            return Ok(Edit::insert(opened, format!("{} ", self.entry())));
        };
        let line = slice(0..first)?.rfind('\n').map_or(0, |at| at + 1);
        let indent: String = slice(line..first)?
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let ending = if between
            .get(..newline)
            .is_some_and(|head| head.ends_with('\r'))
        {
            "\r\n"
        } else {
            "\n"
        };
        Ok(Edit::insert(
            opened + newline + 1,
            format!("{indent}{}{ending}", self.entry()),
        ))
    }

    /// Read the edited page back: it must still parse, and its frontmatter
    /// literal must now open with the id.
    fn reread(&self, source: &Source, edit: &Edit) -> Result<()> {
        let edited = Source::detached(edit.apply(source.text()));
        let opens = Origin::binding(edited.root())
            .and_then(LetBinding::init)
            .is_some_and(|init| match init {
                Expr::Dict(dict) => matches!(
                    dict.items().next(),
                    Some(DictItem::Named(named)) if named.name().get() == Frontmatter::ID
                ),
                _ => false,
            });
        if !edited.root().errors_and_warnings().0.is_empty() {
            return Err(self.refuse(source, None, Refusal::Unparsed));
        }
        if !opens {
            return Err(self.refuse(source, None, Refusal::Unheld));
        }
        Ok(())
    }

    fn refuse(
        &self,
        source: &Source,
        at: Option<&typst::syntax::SyntaxNode>,
        why: Refusal,
    ) -> crate::error::BaudelaireErrorKind {
        let span = at.and_then(|node| Origin::locate(source, node));
        ContentError::unstampable(self.path, source.text(), span, &self.entry(), why, None).into()
    }
}
