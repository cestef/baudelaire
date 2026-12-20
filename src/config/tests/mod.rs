mod arguments;
mod assets;
mod checks;
mod content;
mod defaults;
mod entities;
mod images;
mod languages;
mod provenance;
mod remote;
mod schema;
mod sourcemaps;
mod switches;
mod typst;
mod urls;
mod values;

use crate::config::Config;
use crate::config::dispatch::Section;

pub(super) fn parse(text: &str) -> Config {
    Config::parse(text).expect("should parse")
}

/// The rendered diagnostic of a config that must not parse: message, help and
/// snippet, as a reader actually sees them.
pub(super) fn err(text: &str) -> String {
    let error = Config::parse(text).expect_err("should be refused");
    format!("{:?}", miette::Report::from(error))
}

/// The diagnostic code a config that must not parse reports, which unlike its
/// prose is stable.
pub(super) fn code(text: &str) -> String {
    let error = Config::parse(text).expect_err("should be refused");
    miette::Diagnostic::code(&error).map_or_else(String::new, |code| code.to_string())
}

#[test]
fn client_block_parses_json_scalars() {
    use crate::codegen::Value;
    let cfg = parse("client {\n  env \"prod\"\n  retries 3\n  ratio 0.5\n  beta #true\n}\n");
    let map: std::collections::BTreeMap<_, _> = cfg.client.iter().cloned().collect();
    assert_eq!(map["env"], Value::str("prod"));
    assert_eq!(map["retries"], Value::Int(3));
    assert_eq!(map["ratio"], Value::Float(0.5));
    assert_eq!(map["beta"], Value::Bool(true));
}

#[test]
fn empty_uses_defaults() {
    let cfg = parse("");
    assert_eq!(cfg.lang, "en");
    assert_eq!(cfg.links.style, crate::config::UrlStyle::Clean);
    assert!(cfg.prune.enabled);
    assert!(cfg.html.pretty);
    assert_eq!(cfg.serve.port, 1821);
    assert!(cfg.cache.incremental);
}

#[test]
fn scalars() {
    let cfg = parse(
        r#"
        site "Baudelaire"
        url "https://example.net"
        lang "fr"
        author "Claude"
        content { future #true }
    "#,
    );
    assert_eq!(cfg.site.as_deref(), Some("Baudelaire"));
    assert_eq!(cfg.url.as_deref(), Some("https://example.net"));
    assert_eq!(cfg.lang, "fr");
    assert_eq!(cfg.author.as_deref(), Some("Claude"));
    assert!(cfg.content.future);
}

/// A scope whose settings are `key=value` on one line refuses a `{ }` block.
#[test]
fn err_a_block_on_an_attribute_scope_is_refused() {
    for (config, node) in [
        ("assets { images { optimize { png { level 6 } } } }", "png"),
        (
            "assets { images { optimize { jpeg { quality 70 } } } }",
            "jpeg",
        ),
        (
            r#"generate { manifest { icons { "/i.png" { size 512 } } } }"#,
            "/i.png",
        ),
    ] {
        let err = Config::parse(config).unwrap_err();
        let rendered = format!("{:?}", miette::Report::from(err));
        assert!(
            rendered.contains(&format!("`{node}` takes no block")),
            "{rendered}"
        );
        assert!(rendered.contains("write them as attributes"), "{rendered}");
    }
}

#[test]
fn html_pretty_toggle() {
    let cfg = parse("html {\n  pretty #false\n}\n");
    assert!(!cfg.html.pretty);
}

#[test]
fn nested_parent_sections() {
    let cfg = parse(
        r#"
        paths {
          content "src"
          dist "out"
          static "public-files"
        }
        generate {
          sitemap #false
          robots {
            disallow "/private/"
          }
          llms {
            summary "A test site."
          }
        }
    "#,
    );
    assert_eq!(cfg.paths.content.to_str(), Some("src"));
    assert_eq!(cfg.paths.dist.to_str(), Some("out"));
    assert_eq!(cfg.paths.r#static.to_str(), Some("public-files"));
    assert!(!cfg.generate.sitemap);
    assert_eq!(cfg.client.len(), 0);
    assert!(cfg.generate.robots.enabled);
    assert_eq!(cfg.generate.robots.disallow, vec!["/private/".to_owned()]);
    assert!(cfg.generate.llms.enabled);
    assert_eq!(cfg.generate.llms.summary.as_deref(), Some("A test site."));
}

#[test]
fn err_unknown_key_in_parent_section() {
    let err = Config::parse("paths {\n  bogus \"x\"\n}\n").unwrap_err();
    assert!(
        err.to_string().contains("unknown config key `bogus`"),
        "{err}"
    );
}

#[test]
fn a_key_that_moved_names_where_it_went() {
    let text = "serve {\n  include \"data/*.csv\"\n}\n";
    assert_eq!(code(text), "baudelaire::config::moved");
    let report = err(text);
    assert!(report.contains("paths { include }"), "{report}");
}

#[test]
fn paths_take_a_list_of_globs_a_build_may_read() {
    let cfg = parse("paths {\n  include \"data/*.csv\" \"icons/**\"\n}\n");
    assert_eq!(cfg.paths.include, ["data/*.csv", "icons/**"]);
    assert!(cfg.paths.globs().is_ok());
    let bad = parse("paths {\n  include \"[\"\n}\n");
    assert!(
        bad.paths.globs().is_err(),
        "a bad glob is refused where it is used"
    );
}

#[test]
fn serve_overrides() {
    let cfg = parse(
        r#"
        serve {
          port 8080
          bind "0.0.0.0"
          open #false
          watch #false
        }
    "#,
    );
    assert_eq!(cfg.serve.port, 8080);
    assert_eq!(cfg.serve.bind, "0.0.0.0");
    assert!(!cfg.serve.open);
    assert!(!cfg.serve.watch);
}

#[test]
fn err_unknown_top_key() {
    let err = Config::parse("bogus \"\"").unwrap_err();
    assert!(err.to_string().contains("unknown config key `bogus`"));
}

#[test]
fn err_missing_arg() {
    let err = Config::parse("site").unwrap_err();
    assert!(err.to_string().contains("missing argument"));
}

#[test]
fn err_missing_children() {
    let err = Config::parse("serve").unwrap_err();
    assert!(err.to_string().contains("missing children"));
}

#[test]
fn bare_flag_node_enables() {
    assert!(parse("").prune.enabled);
    assert!(parse("prune").prune.enabled);
    assert!(!parse("prune #false").prune.enabled);
}

#[test]
fn prune_keeps_what_it_is_told_to() {
    assert_eq!(parse("prune").prune.keep.len(), 0);

    let cfg = parse("prune {\n  keep \"themes/**\" \"v*/**\"\n}\n");
    assert!(cfg.prune.enabled, "a block alone still enables");
    assert_eq!(cfg.prune.keep, ["themes/**", "v*/**"]);

    let off = parse("prune #false {\n  keep \"themes/**\"\n}\n");
    assert!(!off.prune.enabled);
    assert_eq!(off.prune.keep, ["themes/**"]);
}

#[test]
fn err_boolean_type() {
    let err = Config::parse("prune \"yes\"").unwrap_err();
    assert!(
        err.to_string().contains("expected boolean, got string"),
        "{err}"
    );
}

#[test]
fn err_boolean_attr_type() {
    let err = Config::parse("content {\n  collections {\n    posts { reverse \"yes\" }\n  }\n}\n")
        .unwrap_err();
    assert!(
        err.to_string().contains("expected boolean, got string"),
        "{err}"
    );
}

#[test]
fn err_port_out_of_range() {
    let err = Config::parse("serve {\n  port 99999\n}\n").unwrap_err();
    assert!(
        err.to_string().contains("port must be 0-65535, got 99999"),
        "{err}"
    );
}

#[test]
fn err_integer_overflows_i64() {
    let err = Config::parse("serve {\n  port 99999999999999999999\n}\n").unwrap_err();
    assert!(err.to_string().contains("out of range"), "{err}");
}

#[test]
fn err_negative_limit_and_minimum() {
    let err = Config::parse("generate {\n  feed {\n    limit -1\n  }\n}\n").unwrap_err();
    assert!(
        err.to_string()
            .contains("`limit` must not be negative, got -1"),
        "{err}"
    );
    let err = Config::parse("generate {\n  search {\n    minimum -2\n  }\n}\n").unwrap_err();
    assert!(
        err.to_string()
            .contains("`minimum` must not be negative, got -2"),
        "{err}"
    );
}

#[test]
fn err_duplicate_format() {
    let err =
        Config::parse("generate {\n  feed {\n    formats \"rss\" \"rss\"\n  }\n}\n").unwrap_err();
    assert!(
        err.to_string().contains("duplicate `rss` in `formats`"),
        "{err}"
    );
}

#[test]
fn err_duplicate_profile() {
    let err = Config::parse("profiles {\n  dev { prune #true }\n  dev { prune #false }\n}\n")
        .unwrap_err();
    assert!(err.to_string().contains("duplicate profile `dev`"), "{err}");
}

#[test]
fn err_unexpected_positional_argument() {
    let err = Config::parse("content {\n  taxonomies {\n    tags \"extra\"\n  }\n}\n").unwrap_err();
    assert!(err.to_string().contains("unexpected argument"), "{err}");
    let err =
        Config::parse("content {\n  collections {\n    posts \"posts/*.typ\" \"extra\"\n  }\n}\n")
            .unwrap_err();
    assert!(err.to_string().contains("unexpected argument"), "{err}");
}

#[test]
fn err_unset_env_var_without_default() {
    let err = Config::parse("site \"${BAUDELAIRE_TEST_UNSET_VAR}\"").unwrap_err();
    let rendered = format!("{:?}", miette::Report::from(err));
    assert!(
        rendered.contains("environment variable `BAUDELAIRE_TEST_UNSET_VAR` is not set"),
        "{rendered}"
    );
    assert!(rendered.contains(":-default"), "{rendered}");
}

#[test]
fn anchors_keep_the_flag_and_gain_a_block() {
    use crate::config::{AnchorConfig, Place};

    let default = Config::default().html.anchors;
    assert!(
        default.enabled,
        "ids are derived unless a site says otherwise"
    );
    assert!(default.levels.is_empty(), "every level, until narrowed");
    assert_eq!(default.link, None, "no link until asked for");

    assert!(!parse("html {\n  anchors #false\n}").html.anchors.enabled);
    assert!(parse("html {\n  anchors\n}").html.anchors.enabled);

    let cfg =
        parse("html {\n  anchors {\n    levels 2 3\n    link \"#\"\n    place \"before\"\n  }\n}");
    let anchors = &cfg.html.anchors;
    assert!(anchors.enabled, "the block's presence is still the switch");
    assert_eq!(anchors.levels, vec![2, 3]);
    assert_eq!(anchors.link.as_deref(), Some("#"));
    assert_eq!(anchors.place, Some(Place::Before));
    assert!(anchors.covers(2) && anchors.covers(3));
    assert!(!anchors.covers(1) && !anchors.covers(4));
    assert!(default.covers(1) && default.covers(6));

    let cleared = parse("html {\n  anchors {\n    link \"\"\n  }\n}");
    assert_eq!(cleared.html.anchors.beside(), None);
    let taken = parse("html {\n  anchors {\n    link \"\"\n    place \"before\"\n  }\n}");
    assert_eq!(
        taken.html.anchors.beside(),
        None,
        "an empty link takes a theme's back"
    );

    let placed = parse("html {\n  anchors {\n    place \"before\"\n  }\n}");
    assert_eq!(
        placed.html.anchors.beside(),
        Some(AnchorConfig::GLYPH),
        "a side alone asks for a link"
    );
    assert_eq!(default.beside(), None);
}

/// There are six heading levels, so `levels 0` and `levels 7` are typos.
#[test]
fn err_a_heading_level_that_is_not_one_is_refused() {
    for text in [
        "html {\n  anchors {\n    levels 0\n  }\n}",
        "html {\n  anchors {\n    levels 2 7\n  }\n}",
    ] {
        assert_eq!(code(text), "baudelaire::config::out_of_range", "{text}");
    }
}

#[test]
fn a_lint_rule_names_its_own_severity_or_follows_strict() {
    use crate::config::{Rule, Severity};

    let lenient = parse("check { }");
    assert_eq!(lenient.check.severity(&Rule::Alt.into()), Severity::Warn);

    let strict = parse("check {\n  strict\n}");
    assert_eq!(strict.check.severity(&Rule::Alt.into()), Severity::Error);
    assert_eq!(
        strict.check.severity(&Rule::Headings.into()),
        Severity::Error
    );

    let mixed = parse("check {\n  strict\n  headings \"warn\"\n  ids \"off\"\n}");
    assert_eq!(mixed.check.severity(&Rule::Alt.into()), Severity::Error);
    assert_eq!(mixed.check.severity(&Rule::Headings.into()), Severity::Warn);
    assert_eq!(mixed.check.severity(&Rule::Ids.into()), Severity::Off);
    assert!(!mixed.check.ids.on());
    assert!(mixed.check.headings.level.on(), "a warning rule still runs");

    let flags = parse("check {\n  strict\n  aria #false\n  alt #true\n  headings\n}");
    assert_eq!(flags.check.severity(&Rule::Aria.into()), Severity::Off);
    assert_eq!(
        flags.check.severity(&Rule::Alt.into()),
        Severity::Error,
        "`#true` is on, and `strict` says how loud"
    );
    assert_eq!(
        flags.check.severity(&Rule::Headings.into()),
        Severity::Error,
        "a bare rule is on, and follows `strict` like any other"
    );
}

/// The shorthand and the block reach the very same handler, and the block is
/// the only place the outline's opening level can be said.
#[test]
fn a_heading_rule_takes_a_severity_or_a_block() {
    use crate::config::{Rule, Severity};

    let shorthand = parse("check {\n  headings \"error\"\n}");
    assert_eq!(
        shorthand.check.severity(&Rule::Headings.into()),
        Severity::Error
    );
    assert_eq!(shorthand.check.headings.start, None);

    let block = parse("check {\n  headings {\n    level \"warn\"\n    start 3\n  }\n}");
    assert_eq!(block.check.severity(&Rule::Headings.into()), Severity::Warn);
    assert_eq!(block.check.headings.start, Some(3));
    assert!(block.check.headings.opens(3));
    assert!(!block.check.headings.opens(4));
}

#[test]
fn err_an_outline_may_not_open_below_the_last_heading_level() {
    assert_eq!(
        code("check {\n  headings {\n    start 7\n  }\n}"),
        "baudelaire::config::out_of_range"
    );
}

#[test]
fn err_a_severity_that_is_not_one_is_refused() {
    assert_eq!(
        code("check {\n  alt \"loud\"\n}"),
        "baudelaire::config::unknown_value"
    );
}

#[test]
fn a_budget_can_report_instead_of_failing() {
    assert!(parse("check { }").check.budget.strict);
    assert!(
        !parse("check {\n  budget {\n    strict #false\n  }\n}")
            .check
            .budget
            .strict
    );
}

/// `OWNED` names sections by string, and `Config::floor` refuses a theme by
/// matching those strings against the blocks it parsed: a name that is not a
/// row key refuses nothing, and refuses it silently.
#[test]
fn every_section_the_theme_sandbox_names_is_a_real_config_key() {
    let keys: Vec<&'static str> = Config::rows().into_iter().map(|row| row.key).collect();
    for owned in Config::OWNED {
        assert!(
            keys.contains(&owned),
            "`{owned}` is in the theme sandbox but is not a top-level key: {keys:?}"
        );
    }
}
