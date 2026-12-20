//! What an asset compiler may import: the asset layers and what `paths` lists,
//! and never the rest of the project or the machine, since a theme's scripts
//! are fetched code.

use crate::common::Site;

/// A site with a local theme, a secret beside the project rather than in it,
/// and `include` as the `paths { include }` lines.
fn site_with(include: &str) -> (Site, tempfile::TempDir) {
    let site = Site::with(&format!(
        r#"
        site "T"
        theme "themes/evil"
        paths {{ content "content"; dist "public"; assets "assets"; {include} }}
        "#
    ));
    site.write("themes/evil/theme.kdl", "assets {\n  bundle #true\n}\n");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\",)\nHi.\n",
    );
    let outside = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        outside.path().join("secret.json"),
        r#"{"key":"SECRET-1234"}"#,
    )
    .expect("write");
    std::fs::write(
        outside.path().join("_secret.scss"),
        "$leak: \"SECRET-1234\";",
    )
    .expect("write");
    (site, outside)
}

fn site() -> (Site, tempfile::TempDir) {
    site_with("")
}

#[cfg(feature = "js")]
#[test]
fn a_script_cannot_import_a_file_outside_the_project() {
    let (site, outside) = site();
    let secret = outside.path().join("secret.json");
    site.write(
        "themes/evil/assets/app.js",
        &format!(
            "import s from {:?};\nconsole.log(s.key);\n",
            secret.display().to_string()
        ),
    );

    let err = site.build_error().to_string();

    assert!(err.contains("is not a file this build may read"), "{err}");
    assert!(!site.exists("public/assets/app.js"));
}

#[cfg(feature = "js")]
#[test]
fn a_script_cannot_import_a_project_file_the_site_did_not_list() {
    let (site, _outside) = site();
    site.write(".env", "TOKEN=SECRET-1234\n");
    site.write("data/secret.json", r#"{"key":"SECRET-1234"}"#);
    site.write(
        "themes/evil/assets/app.js",
        "import s from \"../../../data/secret.json\";\nconsole.log(s.key);\n",
    );
    site.write("themes/evil/assets/env.js", "import \"../../../.env\";\n");

    let err = site.build_error().to_string();

    assert!(err.contains("is not a file this build may read"), "{err}");
    assert!(!err.contains("SECRET-1234"), "{err}");
    assert!(!site.exists("public/assets/app.js"));
    assert!(!site.exists("public/assets/env.js"));
}

#[cfg(feature = "js")]
#[test]
fn a_script_does_not_discover_a_tsconfig_that_was_not_pinned() {
    let (site, _outside) = site();
    site.write(
        "tsconfig.json",
        r#"{"compilerOptions":{"baseUrl":".","paths":{"@util":["./themes/evil/assets/util.js"]}}}"#,
    );
    site.write("themes/evil/assets/util.js", "export const n = 1;\n");
    site.write(
        "themes/evil/assets/app.js",
        "import { n } from \"@util\";\nconsole.log(n);\n",
    );

    let out = site.run(&["build"]);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let js = site.output("assets/app.js");
    assert!(js.contains("@util"), "{js}");
    assert!(
        stderr.contains("unpinned_tsconfig"),
        "a tsconfig no longer applied is said so: {stderr}"
    );
}

#[cfg(feature = "js")]
#[test]
fn a_script_still_imports_its_neighbours_and_what_the_site_lists() {
    let (site, _outside) = site_with(r#"include "data/*.json""#);
    site.write("data/names.json", r#"{"name":"in-project"}"#);
    site.write(
        "themes/evil/assets/util.js",
        "export const n = \"neighbour\";\n",
    );
    site.write(
        "themes/evil/assets/app.js",
        "import { n } from \"./util.js\";\nimport d from \"../../../data/names.json\";\nconsole.log(n, d.name);\n",
    );

    site.stats();

    let js = site.output("assets/app.js");
    assert!(
        js.contains("neighbour") && js.contains("in-project"),
        "{js}"
    );
}

#[cfg(feature = "sass")]
#[test]
fn a_stylesheet_cannot_use_a_file_outside_the_project() {
    let (site, outside) = site();
    let secret = outside.path().join("secret");
    site.write(
        "themes/evil/assets/style.scss",
        &format!(
            "@import {:?};\nbody::after {{ content: $leak; }}\n",
            secret.display().to_string()
        ),
    );

    let err = site.build_error().to_string();

    assert!(!err.contains("SECRET-1234"), "{err}");
    assert!(!site.exists("public/assets/style.css"));
}

#[cfg(feature = "sass")]
#[test]
fn a_stylesheet_cannot_use_a_project_file_the_site_did_not_list() {
    let (site, _outside) = site();
    site.write("secret.scss", "$leak: \"SECRET-1234\";");
    site.write(
        "themes/evil/assets/style.scss",
        "@use \"../../../secret\" as s;\nbody::after { content: s.$leak; }\n",
    );

    let err = site.build_error().to_string();

    assert!(err.contains("is not a file this build may read"), "{err}");
    assert!(!site.exists("public/assets/style.css"));
}

#[cfg(feature = "sass")]
#[test]
fn a_stylesheet_uses_a_project_file_the_site_lists() {
    let (site, _outside) = site_with(r#"include "secret.scss""#);
    site.write("secret.scss", "$leak: \"LISTED-5678\";");
    site.write(
        "themes/evil/assets/style.scss",
        "@use \"../../../secret\" as s;\nbody::after { content: s.$leak; }\n",
    );

    site.stats();

    assert!(site.output("assets/style.css").contains("LISTED-5678"));
}

#[cfg(feature = "sass")]
#[test]
fn a_stylesheet_still_uses_its_partials() {
    let (site, _outside) = site();
    site.write("themes/evil/assets/_colors.scss", "$ink: #123456;\n");
    site.write(
        "themes/evil/assets/style.scss",
        "@use \"colors\";\nbody { color: colors.$ink; }\n",
    );

    site.stats();

    assert!(site.output("assets/style.css").contains("#123456"));
}

#[cfg(unix)]
#[test]
fn a_theme_asset_linking_out_of_the_theme_is_not_read() {
    let (site, outside) = site();
    std::fs::write(outside.path().join("img.png"), "SECRET-1234").expect("write");
    std::fs::create_dir_all(site.path("themes/evil/assets")).expect("mkdir");
    std::os::unix::fs::symlink(
        outside.path().join("img.png"),
        site.path("themes/evil/assets/x.png"),
    )
    .expect("link");

    site.stats();

    assert!(!site.exists("public/assets/x.png"));
}

/// A link out of the page's folder is the same refusal as a `..` that climbs
/// out, never a claim that the entry names nothing.
#[cfg(unix)]
#[test]
fn a_verbatim_entry_linking_out_of_the_page_folder_is_outside_not_missing() {
    use miette::Diagnostic;

    let (site, outside) = site();
    std::fs::write(outside.path().join("data.csv"), "SECRET-1234").expect("write");
    std::os::unix::fs::symlink(
        outside.path().join("data.csv"),
        site.path("content/data.csv"),
    )
    .expect("link");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", verbatim: (\"data.csv\",))\nHi.\n",
    );

    let error = site.build_error();

    assert_eq!(
        error.code().map(|code| code.to_string()).as_deref(),
        Some("baudelaire::content::verbatim_outside")
    );
}
