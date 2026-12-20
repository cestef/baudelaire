//! Inlines local assets referenced by a page as `data:` URIs, under
//! `html { embed true }`. Best-effort: anything that does not resolve to a
//! local asset is left as authored.

use std::path::PathBuf;

use typst_html::{HtmlDocument, tag};

use crate::config::Config;
use crate::digest::Base64;
use crate::error::BaudelaireErrorKind;
use crate::fs::Contained;
use crate::mime::Mime;

use super::{Cx, DocumentExt, ElementExt, Exempt, Externalize, Sheets, Sources, Transform};
use crate::render::{AssetDeps, AssetMap};

/// The [`Transform`] that rewrites local asset references to `data:` URIs.
pub(super) struct Embed;

impl Embed {
    /// How [`Transform::after`] names this pass.
    pub(super) const NAME: &'static str = "embed";
}

impl Transform for Embed {
    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn after(&self) -> &'static [&'static str] {
        &[Exempt::NAME, Externalize::NAME, Sources::NAME, Sheets::NAME]
    }

    fn enabled(&self, config: &Config) -> bool {
        config.html.embed
    }

    /// A `<meta>` is skipped: its URLs are fetched by a scraper that was
    /// handed the URL, and a `data:` URI is nothing it can retrieve.
    fn apply(&self, doc: &mut HtmlDocument, cx: &mut Cx<'_>) {
        let mut inliner = Inliner::new(cx.config, cx.assets);
        doc.walk(|element| {
            if element.tag == tag::meta {
                return;
            }
            element.assets(|value| inliner.inline(value));
        });
        cx.found.invalid.extend(inliner.failed);
        cx.found.assets.extend(inliner.probed);
        cx.found.read.extend(inliner.inlined);
    }
}

/// Resolves local `href`/`src` values to `data:` URIs over the *processed*
/// asset under `dist`, not the raw source, so an embedded asset carries the
/// same bytes a linked one would serve.
struct Inliner<'a> {
    dst: PathBuf,
    /// The leading URL segment a reference must start with to be a local asset,
    /// e.g. `/assets/`.
    prefix: String,
    assets: &'a AssetMap,
    /// The map entries this page's embedded references consulted.
    probed: AssetDeps,
    inlined: Vec<PathBuf>,
    /// The reads that failed for a reason other than the file being absent.
    failed: Vec<BaudelaireErrorKind>,
}

impl<'a> Inliner<'a> {
    fn new(config: &Config, assets: &'a AssetMap) -> Self {
        Self {
            probed: AssetDeps::new(),
            inlined: Vec::new(),
            failed: Vec::new(),
            dst: config.asset_staging(),
            prefix: format!("/{}/", config.asset_name()),
            assets,
        }
    }

    /// The `data:` URI for a local asset reference, `None` to leave it as is.
    ///
    /// A path is recorded before it is read, not after: a reference to a file
    /// that was not there has to invalidate when it appears. It is also checked
    /// before it is joined, and must be: the reference is a page's own text, and
    /// an absolute one would replace the staging root rather than resolve under
    /// it, embedding any file the build can read into the published page.
    fn inline(&mut self, raw: &str) -> Option<String> {
        let resolved = self.assets.resolve(raw);
        self.probed.extend(resolved.probed);
        let served = resolved.url.unwrap_or_else(|| raw.to_owned());
        let rest = served.strip_prefix(&self.prefix)?;
        if rest.contains(['?', '#']) {
            return None;
        }
        let path = Contained::new(rest)?.under(&self.dst);
        self.inlined.push(path.clone());
        let bytes = match crate::fs::present(crate::fs::read(&path)) {
            Ok(bytes) => bytes?,
            Err(failure) => {
                self.failed.push(failure.into());
                return None;
            }
        };
        Some(format!(
            "data:{};base64,{}",
            Mime::of(&path),
            Base64(&bytes)
        ))
    }
}
