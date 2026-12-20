//! The script handler and its rolldown-backed bundler: resolve imports,
//! tree-shake, minify, and serve baudelaire's `baudelaire:*` [`Virtual`]
//! modules (see [`super::module`]) into a user's entry.

use std::path::{Path, PathBuf};

use std::borrow::Cow;
use std::future::Future;
use std::sync::Arc;

use rolldown::plugin::{
    HookLoadArgs, HookLoadOutput, HookLoadReturn, HookUsage, Plugin, Pluginable,
    SharedLoadPluginContext,
};
use rolldown::{BundlerBuilder, BundlerOptions, InputItem, OutputFormat, RawMinifyOptions};
use rolldown_common::CodeSplittingMode;
use rolldown_common::Output;
use rolldown_common::TsConfig;
use rolldown_common::{SourceMapType, StrOrBytes};

use crate::config::{Config, SourceMaps};
use crate::error::{AssetError, Result};
use crate::fs;
use crate::render::AssetMap;

use super::confine::{Confine, Refused};
use super::handler::Scripts;
use super::module::{ModuleCx, Virtual};
use super::{Ctx, Handler, PathExt, Phase, Produced};
use crate::engine::layers::Layered;

/// JavaScript entries: bundled when `bundle` is on, left to the verbatim copy
/// otherwise. Runs in [`Phase::Bundle`], the last phase, so a bundle importing
/// `baudelaire:assets` sees the finalized fingerprint map.
pub(super) struct Script;

impl Handler for Script {
    fn name(&self) -> &'static str {
        "script"
    }

    fn claims(&self, file: &Path, config: &Config) -> bool {
        config.assets.bundling() && Scripts::known(&file.ext().to_ascii_lowercase())
    }

    fn phase(&self) -> Phase {
        Phase::Bundle
    }

    fn sourcemaps(&self, config: &Config) -> SourceMaps {
        config.assets.sourcemap.scripts
    }

    /// A bundle is JavaScript whatever its entry was written in.
    fn rename(&self, rel: &Path) -> PathBuf {
        rel.with_extension("js")
    }

    fn render(&self, file: &Layered, _map: &AssetMap, ctx: &Ctx) -> Result<Produced> {
        let bundler = ctx.bundler.expect("bundler present when bundling");
        bundler.bundle(file)
    }
}

/// Serves every module's source from the [`Confine`], after the [`Virtual`]
/// modules have answered for theirs, so rolldown never opens a module file
/// itself: oxc's resolver takes an absolute or `../` specifier as written, and
/// a theme's script could otherwise inline any file of the build machine.
#[derive(Debug)]
struct Gate {
    confine: Arc<Confine>,
    refused: Refused,
}

impl Plugin for Gate {
    fn name(&self) -> Cow<'static, str> {
        "baudelaire:confine".into()
    }

    fn load(
        &self,
        _ctx: SharedLoadPluginContext,
        args: &HookLoadArgs<'_>,
    ) -> impl Future<Output = HookLoadReturn> + Send {
        let loaded = self
            .confine
            .read(Path::new(args.id), &self.refused)
            .and_then(|bytes| {
                String::from_utf8(bytes)
                    .map_err(|e| self.refused.withhold(AssetError::js(args.id, e)))
            })
            .map(|code| HookLoadOutput {
                code: code.into(),
                ..HookLoadOutput::default()
            });
        async move { Ok(Some(loaded?)) }
    }

    fn register_hook_usage(&self) -> HookUsage {
        HookUsage::Load
    }
}

/// A rolldown-backed JavaScript bundler, owning the Tokio runtime that drives
/// rolldown's async build and the [`Virtual`] plugin serving the virtual
/// modules.
pub(super) struct Js {
    runtime: tokio::runtime::Runtime,
    cwd: PathBuf,
    minify: bool,
    sourcemap: SourceMaps,
    /// The site's pinned `tsconfig.json`, absolute, or none at all: rolldown's
    /// own discovery walks up from each module, past the project root.
    tsconfig: TsConfig,
    plugins: Vec<Arc<dyn Pluginable>>,
    gate: Arc<Gate>,
}

impl Js {
    /// Build the bundler against the finalized site context: call once the
    /// asset map is complete, so `baudelaire:assets` resolves every asset.
    /// Fallible because the runtime spawns threads, which a constrained
    /// container refuses.
    pub(super) fn new(cx: &ModuleCx, confine: Arc<Confine>) -> Result<Self> {
        let gate = Arc::new(Gate {
            confine,
            refused: Refused::default(),
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(AssetError::runtime)?;
        let cwd = fs::plain(fs::canonical(&cx.config.paths.assets)?);
        Ok(Self {
            runtime,
            cwd,
            minify: cx.config.assets.minify.js(),
            sourcemap: cx.config.assets.sourcemap.scripts,
            tsconfig: cx
                .config
                .assets
                .tsconfig
                .as_deref()
                .map_or(Ok(TsConfig::Auto(false)), |path| {
                    Self::tsconfig(&cx.config.root, path)
                })?,
            plugins: vec![Arc::new(Virtual::new(cx)), Arc::clone(&gate) as _],
            gate,
        })
    }

    /// Pin the configured `tsconfig.json`, absolute. Resolved against the
    /// project root, not the bundler's `cwd`, which is the asset directory.
    fn tsconfig(root: &Path, path: &Path) -> Result<TsConfig> {
        let full = root.join(path);
        fs::present(fs::canonicalize(&full))?.map_or_else(
            || Err(AssetError::tsconfig(path.display()).into()),
            |full| Ok(TsConfig::Manual(fs::plain(full))),
        )
    }

    /// Bundle a single entry to its output code: one entry in, one file out,
    /// since the pipeline has nowhere to write the extra chunks code splitting
    /// would produce.
    pub(super) fn bundle(&self, entry: &Layered) -> Result<Produced> {
        let entry = entry.display();
        let import = fs::plain(fs::canonical(&entry)?);
        let options = BundlerOptions {
            input: Some(vec![InputItem {
                name: None,
                import: import.to_string_lossy().into_owned(),
            }]),
            cwd: Some(self.cwd.clone()),
            format: Some(OutputFormat::Esm),
            code_splitting: Some(CodeSplittingMode::Bool(false)),
            minify: self.minify.then(|| RawMinifyOptions::Bool(true)),
            sourcemap: self.sourcemap.wanted().then_some(SourceMapType::File),
            tsconfig: Some(self.tsconfig.clone()),
            ..BundlerOptions::default()
        };
        let mut bundler = BundlerBuilder::default()
            .with_options(options)
            .with_plugins(self.plugins.clone())
            .build()
            .map_err(|e| AssetError::js(entry.display(), e))?;
        self.gate.refused.clear();
        let output = self.runtime.block_on(bundler.generate()).map_err(|e| {
            self.gate
                .refused
                .take()
                .unwrap_or_else(|| AssetError::js(entry.display(), e).into())
        })?;
        let mapped = output.assets.iter().find_map(|asset| match asset {
            Output::Chunk(chunk) if chunk.is_entry => chunk.sourcemap_filename.clone(),
            _ => None,
        });
        let mut code = None;
        let mut map = None;
        for asset in &output.assets {
            match asset {
                Output::Chunk(chunk) if chunk.is_entry && code.is_none() => {
                    code = Some(Self::unlinked(&chunk.code).into_bytes());
                    if let Some(chunk) = chunk.map.as_ref() {
                        map = Some(chunk.to_json_string().into_bytes());
                    }
                }
                Output::Asset(asset)
                    if self.sourcemap.wanted()
                        && mapped.as_deref() == Some(asset.filename.as_str()) =>
                {
                    map.get_or_insert_with(|| match asset.source.clone() {
                        StrOrBytes::Str(text) => text.into_bytes(),
                        StrOrBytes::Bytes(bytes) => bytes,
                    });
                }
                other => {
                    let name = other.filename();
                    return Err(AssetError::js(
                        entry.display(),
                        format!(
                            "bundler produced an extra output this pipeline cannot emit: {name}"
                        ),
                    )
                    .into());
                }
            }
        }
        let bytes =
            code.ok_or_else(|| AssetError::js(entry.display(), "no entry chunk produced"))?;
        Ok(Produced {
            bytes: Some(bytes),
            map,
        })
    }

    /// `code` with a trailing `sourceMappingURL` comment removed: the bundler
    /// names the map after the file it was told to write, and the pipeline
    /// appends a link to the fingerprinted name it actually serves.
    ///
    /// Only the last *line*, and only when it is the whole comment: the marker
    /// is ordinary text inside a string literal, and a dependency carrying one
    /// would otherwise truncate the bundle at it.
    fn unlinked(code: &str) -> String {
        const MARKER: &str = "//# sourceMappingURL=";
        let trimmed = code.trim_end_matches(['\n', '\r']);
        let (head, last) = trimmed
            .rsplit_once('\n')
            .map_or(("", trimmed), |(head, last)| (head, last));
        if last.trim_start().starts_with(MARKER) {
            return head.to_owned();
        }
        code.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::Js;

    /// The marker is ordinary text in a string literal, and `rfind` over the
    /// whole bundle read one as the real trailing comment: everything after a
    /// vendored dependency's copy was dropped.
    #[test]
    fn only_a_trailing_source_map_comment_is_stripped() {
        assert_eq!(
            Js::unlinked("const a = 1;\n//# sourceMappingURL=app.js.map\n"),
            "const a = 1;"
        );
        assert_eq!(
            Js::unlinked("  //# sourceMappingURL=app.js.map"),
            "",
            "a bundle that is only the comment"
        );
        let inline = "const marker = \"//# sourceMappingURL=\";\nexport { marker };\n";
        assert_eq!(Js::unlinked(inline), inline, "a literal is not a comment");
        assert_eq!(Js::unlinked("const a = 1;\n"), "const a = 1;\n");
    }
}
