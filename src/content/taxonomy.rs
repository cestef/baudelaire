//! Generation of taxonomy index pages: for each configured taxonomy with
//! `listing`, a [`Listing`] per term plus one listing every term.

use std::collections::BTreeMap;

use crate::config::Permalink;
use crate::config::{Config, TaxonomyConfig};
use crate::content::entities::{Registries, Registry};
use crate::content::generate::{Generate, PlanCtx};
use crate::content::listing::{Item, Listing, Titlecase};
use crate::content::pagination::Paged;
use crate::content::{Page, Slug, Strings};
use crate::error::{ContentError, Result};

/// Builds the taxonomy index pages for a site.
pub struct Taxonomy;

impl Generate for Taxonomy {
    /// Generate index + term pages for every configured taxonomy that requests
    /// an index, drawing terms from the planned pages' frontmatter. Terms are
    /// grouped per language, so a French and an English `rust` tag are separate
    /// pages.
    fn generate(&self, ctx: &PlanCtx) -> Result<Vec<Page>> {
        let mut out = Vec::new();
        for group in Self::groups(ctx.config, ctx.entities, ctx.pages) {
            group.build(&mut out)?;
        }
        Ok(out)
    }
}

impl Taxonomy {
    /// Every indexed taxonomy's terms, one [`Group`] per taxonomy per language,
    /// the single grouping rule behind the term pages and the per-term feeds.
    pub(crate) fn groups<'a>(
        config: &'a Config,
        entities: &'a Registries,
        pages: &'a [Page],
    ) -> Vec<Group<'a>> {
        config
            .content
            .taxonomies
            .iter()
            .filter(|(_, cfg)| cfg.listing.enabled)
            .flat_map(|(name, cfg)| {
                config
                    .langs()
                    .into_iter()
                    .map(move |lang| Group::new(name, cfg, entities, pages, lang, config))
            })
            .collect()
    }
}

/// One taxonomy's terms and the pages under each, within a single language.
pub(crate) struct Group<'a> {
    /// Taxonomy name, e.g. `tags`; also its URL prefix and section id.
    name: &'a str,
    template: Option<String>,
    /// Members per term page; `None` puts every member on one.
    paginate: Option<usize>,
    /// Path segment before a term page's number.
    prefix: String,
    /// term -> member pages, each term's members in the taxonomy's own order.
    terms: BTreeMap<String, Vec<&'a Page>>,
    /// Every page the plan knows, to find the one that describes a term.
    pages: &'a [Page],
    /// The language whose pages this group indexes; localizes every URL.
    lang: &'a str,
    /// The registry this taxonomy's terms are ids in, when they are, which is
    /// what makes two spellings of one person one term.
    registry: Option<&'a Registry>,
    /// Whether a term written as a page is that page, rather than a listing
    /// generated beside it.
    describe: bool,
    config: &'a Config,
}

impl<'a> Group<'a> {
    fn new(
        name: &'a str,
        cfg: &TaxonomyConfig,
        entities: &'a Registries,
        pages: &'a [Page],
        lang: &'a str,
        config: &'a Config,
    ) -> Self {
        let registry = cfg.entities.as_deref().and_then(|id| entities.get(id));
        let mut terms: BTreeMap<String, Vec<&Page>> = BTreeMap::new();
        for page in pages.iter().filter(|p| p.lang == lang && p.listed(config)) {
            if let Some(values) = page.frontmatter.taxonomies.get(&cfg.key) {
                for term in values {
                    let term = registry.map_or(term.as_str(), |r| r.canonical(term));
                    terms.entry(term.to_owned()).or_default().push(page);
                }
            }
        }
        for members in terms.values_mut() {
            members.sort_by(|a, b| Page::ordered(cfg.sort, cfg.reverse, a, b));
        }
        Self {
            name,
            registry,
            describe: cfg.describe,
            template: cfg.listing.template.clone(),
            paginate: cfg.listing.size,
            prefix: cfg.listing.prefix.clone(),
            terms,
            pages,
            lang,
            config,
        }
    }

    /// A localized URL from already-slugged segments.
    fn url(&self, segments: &[&str]) -> String {
        self.config.localize(self.lang, &Permalink::join(segments))
    }

    /// Emit the index listing and one listing per term, resolving every term's
    /// slug up front so an empty slug or a collision (`C++`/`C--` -> `c`) is a
    /// precise error rather than a silent overwrite. A described term emits
    /// nothing: its page was written by hand and sits at its own permalink.
    fn build(&self, out: &mut Vec<Page>) -> Result<()> {
        if self.terms.is_empty() {
            return Ok(());
        }
        let resolved = self.resolve()?;
        out.push(self.index(&resolved).into_page(self.config)?);
        for term in resolved.iter().filter(|term| term.described.is_none()) {
            self.term(term, out)?;
        }
        Ok(())
    }

    pub(crate) fn lang(&self) -> &'a str {
        self.lang
    }

    /// Each term paired with its localized URL, checked for empty slugs and
    /// collisions (per language, so identical terms across languages never
    /// clash).
    pub(crate) fn resolve(&self) -> Result<Vec<Term<'_>>> {
        let mut seen: BTreeMap<String, &str> = BTreeMap::new();
        let mut resolved = Vec::with_capacity(self.terms.len());
        for (name, members) in &self.terms {
            let slug = Slug::require(name)?.into_string();
            if let Some(prev) = seen.insert(slug.clone(), name) {
                return Err(ContentError::term_collision(self.name, &slug, prev, name).into());
            }
            let described = self.described(name)?;
            resolved.push(Term {
                url: described.map_or_else(
                    || self.url(&[self.name, &slug]),
                    |page| page.permalink.clone(),
                ),
                described,
                name,
                slug,
                members: members.as_slice(),
            });
        }
        Ok(resolved)
    }

    /// The page that declares the entity `term` names, in this group's own
    /// language; a profile written in another language describes nothing here.
    fn described(&self, term: &str) -> Result<Option<&'a Page>> {
        let Some(declared) = self
            .registry
            .filter(|_| self.describe)
            .and_then(|registry| registry.page(term, self.lang))
        else {
            return Ok(None);
        };
        let path = crate::fs::resolved(declared)?;
        for page in self.pages.iter().filter(|page| page.lang == self.lang) {
            if crate::fs::resolved(&page.source)? == path {
                return Ok(Some(page));
            }
        }
        Ok(None)
    }

    /// The `/{name}/` listing of every term with its member count.
    fn index(&self, terms: &[Term<'_>]) -> Listing {
        let items = terms
            .iter()
            .map(|t| Item::noted(t.url.clone(), t.name, t.members.len().to_string()))
            .collect();
        Listing::new(
            self.name,
            Listing::INDEX,
            self.url(&[self.name]),
            Titlecase(self.name).to_string(),
        )
        .items(items)
        .template(self.template.clone())
        .lang(self.lang)
    }

    /// How a term is titled wherever it is presented, its listing page and the
    /// feed beside it alike.
    pub(crate) fn title(&self, term: &Term<'_>) -> String {
        format!("{}: {}", Titlecase(self.name), term.name)
    }

    /// The `/{name}/{term}/` listing of the pages under `term`, chunked when
    /// the taxonomy sets a `paginate` count, through the same [`Paged`] a
    /// collection index uses.
    fn term(&self, term: &Term<'_>, out: &mut Vec<Page>) -> Result<()> {
        let root = [self.name, term.slug.as_str()];
        let paged = Paged::new(
            &root,
            None,
            &self.prefix,
            &term.slug,
            self.paginate.unwrap_or(term.members.len()),
            self.lang,
            self.config,
        );
        let title = self.title(term);
        let strings = Strings::new(self.config, self.lang);
        let chunks = paged.chunks(term.members);
        for (index, members) in chunks.iter().enumerate() {
            let number = index + 1;
            let items = members
                .iter()
                .map(|member| Item::of(member, &strings))
                .collect();
            let listing = Listing::new(
                self.name,
                paged.slug(number),
                paged.url(number),
                paged.title(&title, number),
            )
            .items(items)
            .nav(paged.nav(number, chunks.len()))
            .template(self.template.clone())
            .lang(self.lang);
            out.push(listing.into_page(self.config)?);
        }
        Ok(())
    }
}

/// A taxonomy term with its resolved, collision-checked URL. `members` is a
/// covariant slice so it borrows the group's page vectors without fighting the
/// invariance of `&Vec`.
pub(crate) struct Term<'a> {
    pub(crate) name: &'a str,
    /// The page that describes it, where one does.
    pub(crate) described: Option<&'a Page>,
    slug: String,
    /// The term listing's localized URL (`/fr/tags/rust/`), which a term feed
    /// also sits under.
    pub(crate) url: String,
    pub(crate) members: &'a [&'a Page],
}
