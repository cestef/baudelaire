//! What this binary cannot do ([`GATES`]) and what this site's own config
//! withholds ([`INERT`]), both read once by `Engine::new` so the whole build
//! agrees on one answer.

use std::path::{Path, PathBuf};

use crate::config::{BundleFormat, Config};
use crate::error::Result;
use crate::error::warning::{FeatureMissing, SettingInert};

/// One optional capability, the config that asks for it, and what a binary
/// built without it does instead: the single source of truth for feature
/// degradation.
pub(crate) struct Gate {
    /// The cargo feature that compiles the capability in.
    cargo: &'static str,
    /// Whether this binary has it. Spelled per row because `cfg!` takes a
    /// feature name literally and so cannot be derived from `cargo`.
    compiled: bool,
    /// The config that asks for it, as the author writes it in `config.kdl`.
    setting: &'static str,
    /// Whether this site asked; a probe of the tree that cannot look fails.
    asked: fn(&Config) -> Result<bool>,
    /// What the build produces instead.
    effect: &'static str,
    /// Whether this capability is what rewrites the references *inside* the
    /// files it owns; losing one turns `assets { fingerprint }` off for the
    /// whole build, since a hashed asset would be named by its old spelling.
    rewrites: bool,
}

const GATES: &[Gate] = &[
    Gate {
        cargo: "markdown",
        compiled: cfg!(feature = "markdown"),
        setting: "content { markdown }",
        asked: Gate::markdown,
        effect: "`.md` files under `content/` are not pages, and are left where they lie",
        rewrites: false,
    },
    Gate {
        cargo: "css",
        compiled: cfg!(feature = "css"),
        setting: "assets { minify }",
        asked: |config| Ok(config.assets.minify.css()),
        effect: "stylesheets are copied unminified",
        rewrites: false,
    },
    Gate {
        cargo: "css",
        compiled: cfg!(feature = "css"),
        setting: "assets { targets }",
        asked: |config| Ok(config.assets.targets.any()),
        effect: "stylesheets are copied as written, un-downlevelled and unprefixed",
        rewrites: false,
    },
    Gate {
        cargo: "css",
        compiled: cfg!(feature = "css"),
        setting: "assets { fingerprint }",
        asked: |config| Ok(config.assets.fingerprint),
        effect: "asset filenames are left unhashed, since the `url()` and `@import` references inside stylesheets cannot be rewritten to match",
        rewrites: true,
    },
    Gate {
        cargo: "css",
        compiled: cfg!(feature = "css"),
        setting: "assets { sourcemap }",
        asked: |config| Ok(config.assets.sourcemap.styles.wanted()),
        effect: "no source map is written beside a processed stylesheet",
        rewrites: false,
    },
    Gate {
        cargo: "sass",
        compiled: cfg!(feature = "sass"),
        setting: "a `.scss` or `.sass` file under the asset tree",
        asked: Gate::sass,
        effect: "Sass sources are left where they lie, and no stylesheet is written from them",
        rewrites: false,
    },
    Gate {
        cargo: "js",
        compiled: cfg!(feature = "js"),
        setting: "assets { bundle }",
        asked: |config| Ok(config.assets.bundle),
        effect: "JavaScript is copied verbatim with its imports unresolved, and TypeScript is not published at all",
        rewrites: false,
    },
    Gate {
        cargo: "tailwind",
        compiled: cfg!(feature = "tailwind"),
        setting: "assets { tailwind }",
        asked: |config| Ok(config.assets.tailwind.enabled),
        effect: "no utility stylesheet is generated, and the pages that link one get no rules for the classes they carry",
        rewrites: false,
    },
    Gate {
        cargo: "images",
        compiled: cfg!(feature = "images"),
        setting: "assets { images { optimize } }",
        asked: |config| Ok(config.assets.images.optimize.any()),
        effect: "PNG and JPEG assets are copied unoptimized",
        rewrites: false,
    },
    Gate {
        cargo: "images",
        compiled: cfg!(feature = "images"),
        setting: "assets { images { responsive } }",
        asked: |config| Ok(config.assets.images.responsive.enabled),
        effect: "no width variants are written and no `srcset` is emitted",
        rewrites: false,
    },
    Gate {
        cargo: "cards",
        compiled: cfg!(feature = "cards"),
        setting: "artifacts { cards }",
        asked: |config| Ok(config.artifacts.cards.enabled),
        effect: "no social card is rendered",
        rewrites: false,
    },
    Gate {
        cargo: "pdf",
        compiled: cfg!(feature = "pdf"),
        setting: "artifacts { pdf }",
        asked: |config| Ok(config.artifacts.pdf.enabled()),
        effect: "no PDF is written beside a page, and nothing links to one",
        rewrites: false,
    },
    Gate {
        cargo: "pdf",
        compiled: cfg!(feature = "pdf"),
        setting: "artifacts { bundles { formats \"pdf\" } }",
        asked: |config| Ok(Gate::bundles(config, BundleFormat::Pdf)),
        effect: "no PDF is written for that bundle",
        rewrites: false,
    },
    Gate {
        cargo: "epub",
        compiled: cfg!(feature = "epub"),
        setting: "artifacts { bundles { formats \"epub\" } }",
        asked: |config| Ok(Gate::bundles(config, BundleFormat::Epub)),
        effect: "no EPUB is written for that bundle",
        rewrites: false,
    },
    Gate {
        cargo: "ssh",
        compiled: cfg!(feature = "ssh"),
        setting: Gate::SSH,
        asked: |config| Ok(config.deploy.ssh.is_some()),
        effect: "the SSH destination is skipped",
        rewrites: false,
    },
    Gate {
        cargo: "announce",
        compiled: cfg!(feature = "announce"),
        setting: "announce { standard }",
        asked: |config| Ok(config.announce.standard.is_some()),
        effect: "no verification artifacts are emitted and `announce` is unavailable",
        rewrites: false,
    },
];

/// One config setting that does nothing unless another is also set: the
/// counterpart of [`Gate`] for settings gated by each other rather than by a
/// cargo feature.
pub(super) struct Inert {
    /// The setting that was asked for, as the author writes it in `config.kdl`.
    setting: &'static str,
    /// Whether this site asked.
    asked: fn(&Config) -> bool,
    /// What it depends on.
    needs: &'static str,
    /// Whether that dependency is satisfied.
    met: fn(&Config) -> bool,
    /// What the build produces instead.
    effect: &'static str,
    /// How to make it take effect, or how to stop asking.
    help: &'static str,
}

const INERT: &[Inert] = &[
    Inert {
        setting: "html { highlight { stack } }",
        asked: |config| config.html.highlight.stack,
        needs: "html { highlight { scopes } }",
        met: |config| config.html.highlight.scopes,
        effect: "no span carries a scope at all",
        help: "turn on `scopes` beside it, or drop `stack`",
    },
    Inert {
        setting: "artifacts { bundles }",
        asked: |config| !config.artifacts.bundles.is_empty(),
        needs: "a `collections` list or `site` on each bundle",
        met: |config| config.artifacts.bundles.iter().all(|(_, b)| b.enabled()),
        effect: "that bundle binds no pages, so no document is written",
        help: "name the collections to bind (`collections \"guide\"`), or set `site #true` for the whole site",
    },
    Inert {
        setting: "assets { tsconfig }",
        asked: |config| config.assets.tsconfig.is_some(),
        needs: "assets { bundle }",
        met: |config| config.assets.bundle,
        effect: "TypeScript and JSX are copied verbatim, untransformed",
        help: "turn on `assets { bundle }`, or drop the `tsconfig` path",
    },
    Inert {
        setting: "generate { feed { terms } }",
        asked: |config| config.generate.feed.terms,
        needs: "a taxonomy with `listing`",
        met: |config| {
            config
                .content
                .taxonomies
                .iter()
                .any(|(_, t)| t.listing.enabled)
        },
        effect: "no per-term feed is written",
        help: "set `listing` on the taxonomy whose terms should carry a feed",
    },
    Inert {
        setting: "content { collections { feed } }",
        asked: |config| config.content.collections.iter().any(|(_, c)| c.feed),
        needs: "a `paginate` block on that collection",
        met: |config| {
            config
                .content
                .collections
                .iter()
                .all(|(_, c)| !c.feed || c.paginate.enabled)
        },
        effect: "that collection's feed is not written",
        help: "add `paginate { }` to the collection, which is the page its feed points at",
    },
    Inert {
        setting: "a `feed` beside a collection or a term",
        asked: |config| {
            config.generate.feed.terms || config.content.collections.iter().any(|(_, c)| c.feed)
        },
        needs: "generate { feed { formats } }",
        met: |config| !config.generate.feed.formats.is_empty(),
        effect: "no feed of any kind is written",
        help: "name the formats to write (`formats \"rss\"`), or drop the `feed` that asked",
    },
    Inert {
        setting: "announce { standard { verify } }",
        asked: |config| {
            config
                .announce
                .standard
                .as_ref()
                .is_some_and(|s| s.verify.wellknown || s.verify.links)
        },
        needs: "announce { standard { did } }",
        met: |config| {
            config
                .announce
                .standard
                .as_ref()
                .is_some_and(|s| s.did.is_some())
        },
        effect: "no `.well-known` record and no per-page backlink are emitted, so the publication cannot be verified",
        help: "pin the account's `did`, or turn `verify` off",
    },
    Inert {
        setting: "a `redirect` old path carrying `*`",
        asked: |config| {
            config
                .redirects
                .rules
                .iter()
                .any(|(old, _)| crate::config::Config::wildcard(old))
        },
        needs: "redirects { file }",
        met: |config| config.redirects.file,
        effect: "the pattern is dropped, since a wildcard cannot be an HTML stub",
        help: "turn on `redirects { file }`, or write the old paths out one by one",
    },
    Inert {
        setting: "a `redirect` naming a `status`",
        asked: |config| {
            config
                .redirects
                .rules
                .iter()
                .any(|(_, rule)| rule.needs_rules())
        },
        needs: "redirects { file }",
        met: |config| config.redirects.file,
        effect: "the HTML stub forwards the browser, and no host is told the status",
        help: "turn on `redirects { file }`, or drop the `status` and let it be a permanent move",
    },
    Inert {
        setting: "security { csp }",
        asked: |config| config.security.csp.enabled,
        needs: "headers { }",
        met: |config| config.headers.file,
        effect: "no policy is written, since `_headers` is the file it goes in",
        help: "add a `headers { }` block, or drop the `csp { }` block",
    },
    Inert {
        setting: "security { sri }",
        asked: |config| config.security.sri,
        needs: "assets { fingerprint }",
        met: |config| config.assets.fingerprint,
        effect: "no `integrity` attribute is stamped, since a digest pinned to a name that can change under it blocks the file it was meant to protect",
        help: "turn on `assets { fingerprint }`, which is what makes an asset URL name one exact file",
    },
];

impl Inert {
    /// Walk the table once against a site's config: name every setting that
    /// asked for something the config it sits in cannot deliver.
    pub(super) fn resolve(config: &Config) -> Vec<SettingInert> {
        INERT
            .iter()
            .filter(|inert| (inert.asked)(config) && !(inert.met)(config))
            .map(SettingInert::from)
            .collect()
    }
}

impl From<&Inert> for SettingInert {
    fn from(inert: &Inert) -> Self {
        Self {
            setting: inert.setting,
            needs: inert.needs,
            effect: inert.effect,
            help: inert.help,
        }
    }
}

impl Gate {
    /// The setting the SSH destination is asked for by, named because `deploy`
    /// needs it too and never constructs an `Engine`.
    pub(crate) const SSH: &'static str = "deploy { ssh }";

    /// The gap this binary has at `setting`, or `None` when it has the
    /// capability. For a caller that cannot reach [`Gate::resolve`] and has
    /// already established that the site asked, so `asked` is not consulted.
    pub(crate) fn missing_for(setting: &str) -> Option<FeatureMissing> {
        GATES
            .iter()
            .find(|gate| gate.setting == setting && !gate.compiled)
            .map(FeatureMissing::from)
    }

    /// Whether any bundle asks for `format`, read off the *defaulted* list so
    /// the row still fires for the `pdf` a bundle takes by writing nothing.
    fn bundles(config: &Config, format: BundleFormat) -> bool {
        config
            .artifacts
            .bundles
            .iter()
            .any(|(_, bundle)| bundle.enabled() && bundle.formats().contains(&format))
    }

    /// Every file under `dir`, or none when it is missing.
    fn files(dir: &Path) -> Result<Vec<PathBuf>> {
        crate::fs::present(crate::fs::Root::open(dir))?
            .map_or_else(|| Ok(Vec::new()), |root| root.beneath().files())
    }

    /// Whether this site has markdown pages to lose: the capability is on and
    /// at least one `.md` file sits under the content tree. A filesystem probe
    /// rather than a config read, because a markdown page asks for nothing: it
    /// is a file.
    fn markdown(config: &Config) -> Result<bool> {
        if !config.content.markdown.enabled {
            return Ok(false);
        }
        Ok(Self::files(&config.paths.content)?
            .iter()
            .any(|path| Config::has_ext(path, Config::MARKDOWN)))
    }

    /// Whether this site has a Sass source to lose, probed the way
    /// [`Gate::markdown`] probes the content tree. The theme's tree is not
    /// walked: a theme states the binary it needs.
    fn sass(config: &Config) -> Result<bool> {
        Ok(Self::files(&config.paths.assets)?
            .iter()
            .any(|path| Config::SASS.iter().any(|ext| Config::has_ext(path, ext))))
    }

    /// Walk the table once against a site's config: name every capability it
    /// asked for that this binary lacks, and turn `assets { fingerprint }` off
    /// when what would have kept it honest is missing. Applied before anything
    /// reads the config, so the whole build agrees on one answer.
    pub(super) fn resolve(mut config: Config) -> Result<(Config, Vec<FeatureMissing>)> {
        let mut missing: Vec<&Self> = Vec::new();
        for gate in GATES.iter().filter(|gate| !gate.compiled) {
            if (gate.asked)(&config)? {
                missing.push(gate);
            }
        }
        if missing.iter().any(|gate| gate.rewrites) {
            config.assets.fingerprint = false;
        }
        Ok((
            config,
            missing.into_iter().map(FeatureMissing::from).collect(),
        ))
    }
}

impl From<&Gate> for FeatureMissing {
    fn from(gate: &Gate) -> Self {
        Self {
            setting: gate.setting,
            cargo: gate.cargo,
            effect: gate.effect,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GATES, Gate, INERT, Inert};
    use crate::config::Config;

    fn config(text: &str) -> Config {
        Config::parse(text).expect("should parse")
    }

    #[test]
    fn fingerprinting_without_the_stylesheet_rewriter_is_turned_off_and_reported() {
        let asked = config("assets { fingerprint #true }");
        assert!(asked.assets.fingerprint, "the site asked for it");
        let (resolved, gaps) = Gate::resolve(asked).unwrap();
        assert_eq!(
            resolved.assets.fingerprint,
            cfg!(feature = "css"),
            "kept where stylesheets can be rewritten, dropped where they cannot"
        );
        assert_eq!(
            gaps.iter()
                .any(|gap| gap.setting == "assets { fingerprint }" && gap.cargo == "css"),
            !cfg!(feature = "css"),
            "turning a setting off is never silent"
        );
    }

    /// A feature with no row degrades silently, which is what `epub` did until
    /// it got one: every capability a build can lack is either gated or named
    /// here as gating no setting of its own.
    #[test]
    fn every_optional_capability_owns_a_gate_row() {
        /// Features that gate no config setting: one supplies fonts the binary
        /// falls back from on its own, the other only decides whether `theme`
        /// can fetch, which its own command reports.
        const UNGATED: [&str; 2] = ["embedded-fonts", "themes"];

        for (feature, _) in crate::version::Version::FEATURES {
            let gated = GATES.iter().any(|gate| gate.cargo == *feature);
            assert_eq!(
                gated,
                !UNGATED.contains(feature),
                "`{feature}` has {} gate row",
                if gated { "a" } else { "no" }
            );
        }
    }

    /// A bundle takes `pdf` by writing no `formats` at all, so a row reading
    /// the stored list rather than the defaulted one never fires.
    #[test]
    fn a_bundle_asks_for_the_format_it_defaults_to() {
        let cfg = config("artifacts {\n  bundles {\n    guide { collections \"guide\" }\n  }\n}");
        assert!(
            Gate::bundles(&cfg, crate::config::BundleFormat::Pdf),
            "a bundle with no `formats` still asks for a PDF"
        );
        assert!(!Gate::bundles(&cfg, crate::config::BundleFormat::Epub));

        let epub = config(
            "artifacts {\n  bundles {\n    guide { collections \"guide\"; formats \"epub\" }\n  }\n}",
        );
        assert!(Gate::bundles(&epub, crate::config::BundleFormat::Epub));
        assert!(!Gate::bundles(&epub, crate::config::BundleFormat::Pdf));

        let unbound = config("artifacts {\n  bundles {\n    guide { }\n  }\n}");
        assert!(
            !Gate::bundles(&unbound, crate::config::BundleFormat::Pdf),
            "a bundle binding nothing asks for nothing"
        );
    }

    #[test]
    fn a_site_asking_for_nothing_optional_is_untouched() {
        let (resolved, gaps) = Gate::resolve(config("")).unwrap();
        assert!(!resolved.assets.fingerprint);
        assert!(gaps.is_empty());
    }

    #[test]
    fn markdown_is_asked_for_by_a_page_on_disk_not_by_a_config_node() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let content = tmp.path().join("content");
        crate::fs::create_dir_all(content.join("posts")).expect("content tree");
        let site = |text: &str| {
            let mut config = config(text);
            config.paths.content.clone_from(&content);
            config
        };
        assert!(!Gate::markdown(&site("")).unwrap());
        crate::fs::write(content.join("posts/a.typ"), "= a\n").expect("typst page");
        assert!(!Gate::markdown(&site("")).unwrap());
        crate::fs::write(content.join("posts/b.md"), "# b\n").expect("markdown page");
        assert!(Gate::markdown(&site("")).unwrap());
        assert!(!Gate::markdown(&site("content { markdown #false }")).unwrap());
    }

    #[test]
    fn a_gap_is_looked_up_by_the_setting_that_asks_for_it() {
        let ssh = Gate::missing_for(Gate::SSH);
        assert_eq!(ssh.is_some(), !cfg!(feature = "ssh"));
        if let Some(gap) = ssh {
            assert_eq!(gap.cargo, "ssh");
            assert_eq!(gap.setting, Gate::SSH);
        }
        assert!(Gate::missing_for("deploy { carrier-pigeon }").is_none());
    }

    /// A gate and an inert row both name a setting as prose the author would
    /// recognise, and a diagnostic that names a spelling the parser never
    /// accepted sends them looking for a key that is not there.
    #[test]
    fn every_setting_a_row_names_is_a_config_key() {
        let named = GATES
            .iter()
            .map(|gate| gate.setting)
            .chain(INERT.iter().flat_map(|inert| [inert.setting, inert.needs]));
        for setting in named {
            let Some(key) = dotted(setting) else {
                continue;
            };
            assert!(
                crate::config::key::Key::new(&key).resolved().is_some(),
                "`{setting}` reads as `{key}`, which is not a config key"
            );
        }
    }

    /// One `a { b { c } }` setting as the dotted key it names, or `None` for a
    /// row that describes a shape rather than naming a key.
    fn dotted(setting: &str) -> Option<String> {
        if setting.starts_with("a ") || setting.contains('`') {
            return None;
        }
        let key: Vec<&str> = setting
            .split('{')
            .map(|part| part.trim_end_matches(['}', ' ']).trim())
            .filter(|part| !part.is_empty())
            .map(|part| part.split_whitespace().next().unwrap_or(part))
            .collect();
        (!key.is_empty()).then(|| key.join("."))
    }

    #[test]
    fn every_gate_names_a_distinct_setting() {
        for (i, gate) in GATES.iter().enumerate() {
            assert!(
                !GATES[i + 1..].iter().any(|o| o.setting == gate.setting),
                "`{}` is claimed by two gates",
                gate.setting
            );
        }
    }

    #[test]
    fn each_inert_setting_reports_until_its_dependency_is_set() {
        let cases = [
            (
                "generate { feed { terms } }",
                "generate { feed { formats \"rss\"; terms #true } }",
                "generate { feed { formats \"rss\"; terms #true } }\ncontent { taxonomies { tags { listing } } }",
            ),
            (
                "announce { standard { verify } }",
                "announce { standard { handle \"a.example\" } }",
                "announce { standard { handle \"a.example\"; did \"did:plc:x\" } }",
            ),
            (
                "a `redirect` old path carrying `*`",
                "redirects {\n  rules {\n    \"/latest/*\" \"/:splat\"\n  }\n}",
                "redirects {\n  file #true\n  rules {\n    \"/latest/*\" \"/:splat\"\n  }\n}",
            ),
        ];
        for (setting, asked, satisfied) in cases {
            let named = |text| {
                Inert::resolve(&config(text))
                    .iter()
                    .any(|i| i.setting == setting)
            };
            assert!(named(asked), "`{setting}` did not report on `{asked}`");
            assert!(
                !named(satisfied),
                "`{setting}` still reports once its dependency is set"
            );
        }
    }

    #[test]
    fn every_inert_row_names_a_distinct_setting() {
        for (i, inert) in INERT.iter().enumerate() {
            assert!(
                !INERT[i + 1..].iter().any(|o| o.setting == inert.setting),
                "`{}` is claimed by two rows",
                inert.setting
            );
        }
    }
}
