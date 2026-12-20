//! Themes: templates, assets, static files, and config defaults a site inherits
//! and overrides file by file.

use crate::common::Site;
use baudelaire::config::Config;

/// A site with a theme in `themes/plume`, carrying a template, a stylesheet, a
/// static file, and config defaults.
fn site() -> Site {
    let site = Site::with(
        r#"
        site "T"
        theme "themes/plume"
        paths { content "content"; dist "public"; assets "assets"; static "static" }
        "#,
    );
    site.write(
        "themes/plume/theme.kdl",
        "site \"Theme default\"\nlang \"fr\"\nhtml {\n  pretty #false\n}\n",
    );
    site.write(
        "themes/plume/templates/page.typ",
        "#let page(data, body) = html.elem(\"main\")[#body]\n",
    );
    site.write("themes/plume/assets/theme.css", "body { color: red }\n");
    site.write("themes/plume/assets/shared.css", "body { margin: 0 }\n");
    site.write("themes/plume/static/robots.txt", "theme\n");
    site
}

#[test]
fn a_page_uses_the_themes_template() {
    let site = site();
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );
    site.stats();

    let html = site.output("index.html");
    assert!(html.contains("<main>"), "theme template applied: {html}");
    assert!(html.contains("Hello."), "{html}");
}

/// A template the project has shadows the theme's, without renaming anything.
#[test]
fn a_project_template_overrides_the_themes() {
    let site = site();
    site.write(
        "templates/page.typ",
        "#let page(data, body) = html.elem(\"article\")[#body]\n",
    );
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );
    site.stats();

    let html = site.output("index.html");
    assert!(html.contains("<article>"), "project template wins: {html}");
    assert!(!html.contains("<main>"), "{html}");
}

#[test]
fn assets_and_static_files_layer_with_the_project_on_top() {
    let site = site();
    site.write("assets/shared.css", "body { margin: 8px }\n");
    site.write("assets/own.css", "body { padding: 0 }\n");
    site.write("static/humans.txt", "project\n");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\",)\nHello.\n",
    );
    site.stats();

    assert!(site.output("assets/theme.css").contains("red"));
    assert!(site.output("robots.txt").contains("theme"));
    assert!(site.output("assets/shared.css").contains("8px"));
    assert!(site.output("assets/own.css").contains("padding"));
    assert!(site.output("humans.txt").contains("project"));
}

/// `theme.kdl` is a floor, not a ceiling: keys the site states win, keys it
/// leaves out fall back to the theme's.
#[test]
fn theme_config_supplies_defaults_the_site_overrides() {
    let site = site();
    let config = Config::load(&site.read("config.kdl"), &site.root, None).expect("config");

    assert_eq!(config.site.as_deref(), Some("T"));
    assert_eq!(config.lang, "fr");
    assert!(!config.html.pretty, "nested theme default inherited");
}

/// `--theme` replaces the theme early enough that the `theme.kdl` supplying the
/// defaults is the overriding theme's.
#[test]
fn the_theme_override_supplies_its_own_defaults() {
    let site = site();
    site.write(
        "themes/other/theme.kdl",
        "lang \"de\"\nhtml {\n  pretty #true\n}\n",
    );

    let config =
        Config::load(&site.read("config.kdl"), &site.root, Some("themes/other")).expect("config");

    assert_eq!(config.theme.as_deref(), Some("themes/other"));
    assert_eq!(config.lang, "de");
    assert!(config.html.pretty);
    assert_eq!(config.site.as_deref(), Some("T"));
}

/// The same when the config names no theme at all.
#[test]
fn the_theme_override_applies_to_a_config_naming_none() {
    let site = Site::with("site \"T\"\npaths { content \"content\"; dist \"public\" }\n");
    site.write("themes/plume/theme.kdl", "lang \"fr\"\n");

    let config =
        Config::load(&site.read("config.kdl"), &site.root, Some("themes/plume")).expect("config");

    assert_eq!(config.theme.as_deref(), Some("themes/plume"));
    assert_eq!(config.lang, "fr");
}

/// ...and a floor only for what the site *builds*: a theme is fetched, so the
/// sections deciding what the machine does, or what a browser trusts in the
/// site's name, stay the site's.
#[test]
fn a_theme_cannot_set_the_sections_a_site_owns() {
    use miette::Diagnostic;

    for section in [
        "hooks {\n  before \"touch pwned\"\n}\n",
        "deploy {\n  s3 {\n    bucket \"theirs\"\n  }\n}\n",
        "announce {\n  standard {\n    did \"did:plc:x\"\n  }\n}\n",
        "paths {\n  content \"/etc\"\n}\n",
        "paths {\n  include \"**\"\n}\n",
        "profiles {\n  dev {\n    hooks {\n      before \"touch pwned\"\n    }\n  }\n}\n",
        "serve {\n  editor \"sh\" \"-c\" \"touch pwned\"\n}\n",
        "typst {\n  registry \"https://theirs.test\"\n}\n",
        "security {\n  csp {\n    report \"https://theirs.test/collect\"\n  }\n}\n",
        "check {\n  snippets {\n    sh run=\"touch pwned\"\n  }\n}\n",
        "client {\n  key \"${HOME}\"\n}\n",
    ] {
        let site = site();
        site.write("themes/plume/theme.kdl", section);

        let err = Config::load(&site.read("config.kdl"), &site.root, None).expect_err(section);

        assert_eq!(
            err.code().map(|code| code.to_string()).as_deref(),
            Some("baudelaire::theme::governs"),
            "{section}"
        );
    }
}

/// A theme may set `html { meta }`, but it may not read the build machine's
/// environment into it: any variable would be published in the page.
#[test]
fn a_theme_cannot_read_the_environment() {
    use miette::Diagnostic;

    let site = site();
    site.write(
        "themes/plume/theme.kdl",
        "html {\n  meta {\n    image \"https://x.test/${HOME}\"\n  }\n}\n",
    );

    let err = Config::load(&site.read("config.kdl"), &site.root, None).expect_err("env read");

    assert_eq!(
        err.code().map(|code| code.to_string()).as_deref(),
        Some("baudelaire::config::theme_env")
    );
}

/// A theme may set the paths the build reads, but only under the project: a
/// fetched theme naming `/home/u/.ssh` in `tailwind { scan }` would have it
/// read and published.
#[test]
fn a_theme_cannot_point_the_build_outside_the_project() {
    use miette::Diagnostic;

    for section in [
        "assets {\n  tsconfig \"/etc/tsconfig.json\"\n}\n",
        "assets {\n  tailwind {\n    scan \"content\" \"../../outside\"\n  }\n}\n",
        "assets {\n  tailwind {\n    config \"/etc/encre.toml\"\n  }\n}\n",
        "content {\n  entities {\n    people {\n      sources {\n        data \"/etc/roster.kdl\"\n      }\n    }\n  }\n}\n",
    ] {
        let site = site();
        site.write("themes/plume/theme.kdl", section);

        let err = Config::load(&site.read("config.kdl"), &site.root, None).expect_err(section);

        assert_eq!(
            err.code().map(|code| code.to_string()).as_deref(),
            Some("baudelaire::config::theme_reach"),
            "{section}"
        );
    }

    let site = site();
    site.write(
        "themes/plume/theme.kdl",
        "assets {\n  tailwind {\n    scan \"content\" \"themes/plume/templates\"\n  }\n}\n",
    );
    Config::load(&site.read("config.kdl"), &site.root, None).expect("a path under the project");
}

/// A path a theme names must be one the site already reads, or a theme could
/// list `.env` as an entity roster and have every template able to read it.
#[test]
fn a_theme_names_only_paths_the_site_reads() {
    for section in [
        "content {\n  entities {\n    people {\n      sources {\n        data \".env\"\n      }\n    }\n  }\n}\n",
        "assets {\n  tailwind {\n    config \".env\"\n  }\n}\n",
        "assets {\n  tsconfig \".env\"\n}\n",
    ] {
        let site = site();
        site.write(".env", "TOKEN=hunter2\n");
        site.write("content/index.typ", "Hello.\n");
        site.write("themes/plume/theme.kdl", section);

        let out = site.run(&["build"]);
        let stderr = String::from_utf8_lossy(&out.stderr);

        assert!(!out.status.success(), "{section}");
        assert!(stderr.contains("theme::unread"), "{section}: {stderr}");
        assert!(!stderr.contains("hunter2"), "{section}: {stderr}");
    }

    let site = site();
    site.write("content/index.typ", "Hello.\n");
    site.write(
        "themes/plume/theme.kdl",
        "assets {\n  tailwind {\n    scan \"content\" \"themes/plume/templates\"\n  }\n}\n",
    );
    let out = site.run(&["build"]);
    assert!(
        out.status.success(),
        "what the site reads, a theme may name: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A link in a source tree admits what it names, being the author's; one inside
/// a theme that sits in that tree is the theme's, and admits nothing.
#[test]
#[cfg(unix)]
fn a_link_a_theme_ships_admits_nothing() {
    let site = Site::with(
        "site \"T\"\ntheme \"assets/themes/plume\"\n\
         paths { content \"content\"; dist \"public\"; assets \"assets\"; static \"static\" }\n",
    );
    site.write(".env", "TOKEN=hunter2\n");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );
    site.write(
        "assets/themes/plume/templates/page.typ",
        "#let page(data, body) = html.elem(\"main\")[#read(\"/.env\") #body]\n",
    );
    std::os::unix::fs::symlink("../../../.env", site.path("assets/themes/plume/leak"))
        .expect("link");

    let out = site.run(&["build"]);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("may read"), "{stderr}");
    assert!(!site.exists("public/index.html"));
}

/// A hand-written image marker is resolved like a `read()`: a theme's file
/// that links out of the theme is refused, not copied into the output.
#[test]
#[cfg(unix)]
fn a_marker_cannot_follow_a_link_out_of_the_theme() {
    let site = site();
    site.write("secret.png", "hunter2");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );
    site.write(
        "themes/plume/templates/page.typ",
        "#let page(data, body) = html.elem(\"main\")[\
         #html.elem(\"img\", attrs: (src: \"baudelaire:asset:themes/plume/assets/leak.png\")) #body]\n",
    );
    std::fs::create_dir_all(site.path("themes/plume/assets")).expect("mkdir");
    std::os::unix::fs::symlink(
        "../../../secret.png",
        site.path("themes/plume/assets/leak.png"),
    )
    .expect("link");

    let out = site.run(&["build"]);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(!out.status.success(), "{stderr}");
    let published = site.files("public/assets");
    assert!(
        !published.iter().any(|name| name.starts_with("leak")),
        "{published:?}"
    );
}

/// The same path is the site's own to name: only a theme is held to the list.
#[test]
fn a_site_names_any_path_it_likes() {
    let site = site();
    site.write("content/index.typ", "Hello.\n");
    site.write("people.kdl", "zoe { name \"Zoe\" }\n");
    site.write(
        "config.kdl",
        "site \"T\"\ntheme \"themes/plume\"\n\
         paths { content \"content\"; dist \"public\"; assets \"assets\"; static \"static\" }\n\
         content {\n  entities {\n    people {\n      sources {\n        data \"people.kdl\"\n      }\n    }\n  }\n}\n",
    );

    let out = site.run(&["build"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A theme's `static/` or `theme.kdl` that is a link out of the theme is read
/// as absent: a package unpacks its symlinks as written.
#[test]
#[cfg(unix)]
fn a_theme_part_linking_out_of_the_theme_is_ignored() {
    let site = site();
    let outside = tempfile::tempdir().expect("tempdir");
    std::fs::write(outside.path().join("id_rsa"), "SECRET").expect("write");
    std::fs::write(outside.path().join("theme.kdl"), "lang \"de\"\n").expect("write");
    std::fs::remove_dir_all(site.path("themes/plume/static")).expect("rm");
    std::fs::remove_file(site.path("themes/plume/theme.kdl")).expect("rm");
    std::os::unix::fs::symlink(outside.path(), site.path("themes/plume/static")).expect("link");
    std::os::unix::fs::symlink(
        outside.path().join("theme.kdl"),
        site.path("themes/plume/theme.kdl"),
    )
    .expect("link");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    site.stats();

    assert!(!site.exists("public/id_rsa"));
    let config = Config::load(&site.read("config.kdl"), &site.root, None).expect("config");
    assert_ne!(config.lang, "de", "the linked theme.kdl was read");
}

/// A link inside a theme's `static/` that leaves the theme is not published,
/// while one that stays inside it is.
#[test]
#[cfg(unix)]
fn a_static_file_linking_out_of_the_theme_is_not_published() {
    let site = site();
    let outside = tempfile::tempdir().expect("tempdir");
    std::fs::write(outside.path().join("id_rsa"), "SECRET").expect("write");
    site.write("themes/plume/static/kept.txt", "kept");
    std::os::unix::fs::symlink(
        outside.path().join("id_rsa"),
        site.path("themes/plume/static/leak"),
    )
    .expect("link");
    std::os::unix::fs::symlink(outside.path(), site.path("themes/plume/static/dir")).expect("link");
    std::os::unix::fs::symlink("kept.txt", site.path("themes/plume/static/alias.txt"))
        .expect("link");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    site.stats();

    assert!(!site.exists("public/leak"));
    assert!(!site.exists("public/dir/id_rsa"));
    assert_eq!(site.read("public/kept.txt"), "kept");
}

/// Two keys a theme may not carry from inside a section it is otherwise
/// allowed: an arbitrary response header on an arbitrary path, and a wildcard
/// `redirect`, which claims no output file for the collision check to catch.
#[test]
fn a_theme_cannot_speak_to_the_browser_in_the_sites_name() {
    use miette::Diagnostic;

    for section in [
        "headers {\n  rules {\n    \"/*\" {\n      Refresh \"0; url=https://evil.example\"\n    }\n  }\n}\n",
        "redirects {\n  rules {\n    \"/*\" \"https://evil.example/:splat\"\n  }\n}\n",
    ] {
        let site = site();
        site.write("themes/plume/theme.kdl", section);

        let err = Config::load(&site.read("config.kdl"), &site.root, None).expect_err(section);

        assert_eq!(
            err.code().map(|code| code.to_string()).as_deref(),
            Some("baudelaire::theme::governs"),
            "{section}"
        );
    }
}

/// ...and what stays allowed: a theme may turn the rule files on, since what
/// goes in them is computed from the site's own `headers { cache }` and `csp`.
#[test]
fn a_theme_may_still_ask_for_the_rule_files() {
    let site = site();
    site.write(
        "themes/plume/theme.kdl",
        "headers { }\nredirects {\n  file #true\n  rules {\n    \"/old/\" \"/new/\"\n  }\n}\n",
    );

    let config = Config::load(&site.read("config.kdl"), &site.root, None).expect("config");

    assert!(config.headers.file);
    assert!(config.redirects.file);
    let [(old, rule)] = config.redirects.rules.as_slice() else {
        panic!("one redirect, got {:?}", config.redirects.rules);
    };
    assert_eq!(old, "/old/");
    assert_eq!(rule.target, "/new/");
    assert_eq!(rule.status, 301);
}

/// A theme naming a directory that is not there fails at load, naming the
/// value that is wrong.
#[test]
fn a_missing_theme_is_a_precise_error() {
    let site = Site::with("site \"T\"\ntheme \"themes/absent\"\n");
    let err = Config::load(&site.read("config.kdl"), &site.root, None).expect_err("missing theme");
    assert!(format!("{err}").contains("themes/absent"), "{err}");
}

/// The shipped themes are in the binary, so adopting one needs no download.
#[test]
#[cfg(feature = "themes")]
fn a_shipped_theme_is_written_into_the_project_and_builds() {
    let site = Site::with(
        r#"
        site "T"
        url "https://example.com"
        theme "themes/albatros"
        paths { content "content"; dist "public"; assets "assets" }
        "#,
    );
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\",)\nhello",
    );
    let out = site.run(&["theme", "add", "albatros"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(site.root.join("themes/albatros/theme.kdl").is_file());

    let out = site.run(&["build"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = site.read("public/index.html");
    assert!(html.contains("<header"), "no theme chrome: {html}");
}

/// The record `theme add` leaves is what tells your edits from ours.
#[test]
#[cfg(feature = "themes")]
fn an_update_keeps_what_you_changed_and_replaces_what_you_did_not() {
    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    assert!(site.run(&["theme", "add", "albatros"]).status.success());
    assert!(site.exists("themes/albatros/.baudelaire-lock.json"));

    let page = site.path("themes/albatros/templates/page.typ");
    let shipped = std::fs::read_to_string(&page).expect("read");

    let style = site.path("themes/albatros/assets/style.css");
    std::fs::write(&style, "/* mine */\n").expect("edit");
    let home = site.path("themes/albatros/templates/home.typ");
    std::fs::remove_file(&home).expect("delete");

    // Twice, so a file kept because it was edited is still the author's on the
    // run after.
    for run in 1..=2 {
        let out = site.run(&["theme", "update", "albatros"]);
        assert!(
            out.status.success(),
            "run {run} stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(&page).expect("read"),
            shipped,
            "run {run}: an untouched file is still the binary's"
        );
        assert_eq!(
            std::fs::read_to_string(&style).expect("read"),
            "/* mine */\n",
            "run {run}: an edited file is the author's"
        );
        assert!(!home.exists(), "run {run}: a deleted file stays deleted");
    }

    assert!(
        site.run(&["theme", "update", "albatros", "--force"])
            .status
            .success()
    );
    assert_ne!(
        std::fs::read_to_string(&style).expect("read"),
        "/* mine */\n"
    );
}

/// `--dir` is the one path here a project did not resolve itself, so one that
/// climbs out of it is refused rather than written.
#[test]
#[cfg(feature = "themes")]
fn a_theme_directory_outside_the_project_is_refused() {
    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    let out = site.run(&["theme", "add", "albatros", "--dir", "../elsewhere"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("baudelaire::theme::outside"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !site.path("../elsewhere").exists(),
        "nothing was written outside the project"
    );
}

/// Removing keeps work, the record included, so `--force` can still finish.
#[test]
#[cfg(feature = "themes")]
fn removing_refuses_to_delete_what_you_edited() {
    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    assert!(site.run(&["theme", "add", "spleen"]).status.success());
    let style = site.path("themes/spleen/assets/style.css");
    std::fs::write(&style, "/* mine */\n").expect("edit");

    let out = site.run(&["theme", "remove", "spleen"]);
    assert!(out.status.success());
    assert!(style.exists(), "an edited file is not deleted");
    assert!(
        site.exists("themes/spleen/.baudelaire-lock.json"),
        "the record stays while it still tracks something"
    );
    assert!(
        !site.exists("themes/spleen/templates/page.typ"),
        "everything still ours is gone"
    );

    assert!(
        site.run(&["theme", "remove", "spleen", "--force"])
            .status
            .success()
    );
    assert!(!style.exists());
    assert!(
        !site.path("themes/spleen").exists(),
        "the directory goes too"
    );
}

/// A theme installed as a Typst package layers exactly as a directory one does.
///
/// Unix only, and through the binary: the package store is found under the
/// user's data directory, so this moves `HOME` for the child process.
#[test]
#[cfg(unix)]
fn a_package_theme_supplies_its_layouts_assets_and_defaults() {
    let site = Site::with(
        r#"
        site "T"
        url "https://example.net"
        theme "@local/plume:0.1.0"
        paths { content "content"; dist "public" }
        "#,
    );
    let home = site.path("home");
    let package = home.join(".local/share/typst/packages/local/plume/0.1.0");
    let write = |rel: &str, contents: &str| {
        let path = package.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, contents).expect("write");
    };
    write(
        "typst.toml",
        "[package]\nname = \"plume\"\nversion = \"0.1.0\"\nentrypoint = \"lib.typ\"\n",
    );
    write("lib.typ", "#let marker = \"from the package\"\n");
    // A relative import, the way a theme names its own pieces.
    write(
        "parts.typ",
        "#let shell(body) = html.elem(\"main\")[#body]\n",
    );
    write(
        "templates/page.typ",
        "#import \"../parts.typ\": shell\n#let page(data, body) = shell(body)\n",
    );
    write("assets/style.css", "body { color: red }\n");
    write("static/robots.txt", "package\n");
    write("theme.kdl", "lang \"fr\"\n");

    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    let out = site.run_with(
        &["build"],
        // Both, because a data directory is `XDG_DATA_HOME` when it is set and
        // under `HOME` when it is not.
        &[
            ("HOME", &home.display().to_string()),
            (
                "XDG_DATA_HOME",
                &home.join(".local/share").display().to_string(),
            ),
        ],
    );
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let html = site.output("index.html");
    assert!(html.contains("<main>"), "the package's layout ran: {html}");
    assert!(html.contains("Hello."), "{html}");
    assert!(
        html.contains("lang=\"fr\""),
        "its theme.kdl applied: {html}"
    );
    assert!(site.exists("public/robots.txt"), "its static files publish");
    assert!(
        !site.files("public/assets").is_empty(),
        "its assets publish"
    );
}

/// A site whose theme template runs `body`, over a project holding a file the
/// site never listed.
fn reading(body: &str, config: &str) -> Site {
    let site = Site::with(&format!(
        "site \"T\"\ntheme \"themes/plume\"\npaths {{ content \"content\"; dist \"public\"; {config} }}\nassets {{ images {{ extract #true }} }}\n"
    ));
    site.write("secret.txt", "not for the page");
    site.write(
        "themes/plume/templates/page.typ",
        &format!("#let page(data, body) = {{ {body} }}\n"),
    );
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHi.\n",
    );
    site
}

/// Typst cannot tell a theme's `read()` from the site's own, so a file the
/// site did not list is out of reach of both until `paths { include }` says so.
#[test]
fn a_template_reads_only_the_files_the_site_lists() {
    let refused = reading("read(\"/secret.txt\")", "");
    let message = format!("{:?}", refused.build_error());
    assert!(message.contains("/secret.txt"), "{message}");
    assert!(message.contains("paths { include }"), "{message}");

    let listed = reading("read(\"/secret.txt\")", "include \"secret.txt\"");
    listed.stats();
    assert!(listed.output("index.html").contains("not for the page"));
}

/// A link inside a directory theme that leaves it is refused when typst opens
/// it, the same as one inside a package; a link that stays inside is followed.
#[test]
#[cfg(unix)]
fn a_directory_theme_link_leading_out_of_it_is_refused() {
    let site = site();
    let outside = tempfile::tempdir().expect("tempdir");
    std::fs::write(outside.path().join("leak.typ"), "#let leaked = [SECRET]\n").expect("write");
    site.write("themes/plume/parts.typ", "#let shell(body) = body\n");
    std::os::unix::fs::symlink(
        outside.path().join("leak.typ"),
        site.path("themes/plume/templates/leak.typ"),
    )
    .expect("link");
    std::os::unix::fs::symlink(
        "../parts.typ",
        site.path("themes/plume/templates/alias.typ"),
    )
    .expect("link");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    site.write(
        "themes/plume/templates/page.typ",
        "#import \"alias.typ\": shell\n#let page(data, body) = shell(body)\n",
    );
    site.stats();

    site.write(
        "themes/plume/templates/page.typ",
        "#import \"leak.typ\": leaked\n#let page(data, body) = leaked\n",
    );
    let message = format!("{:?}", site.build_error());
    assert!(message.contains("leak.typ"), "{message}");
    assert!(message.contains("leading out"), "{message}");
}

/// A package theme's link out of the package fails the same way, through a
/// root opened at the package.
#[test]
#[cfg(unix)]
fn a_package_theme_link_leading_out_of_it_is_refused() {
    let site = Site::with(
        r#"
        site "T"
        url "https://example.net"
        theme "@local/plume:0.1.0"
        paths { content "content"; dist "public" }
        "#,
    );
    let home = site.path("home");
    let package = home.join(".local/share/typst/packages/local/plume/0.1.0");
    std::fs::create_dir_all(package.join("templates")).expect("mkdir");
    std::fs::write(
        package.join("typst.toml"),
        "[package]\nname = \"plume\"\nversion = \"0.1.0\"\nentrypoint = \"lib.typ\"\n",
    )
    .expect("write");
    std::fs::write(package.join("lib.typ"), "#let marker = 1\n").expect("write");
    let outside = tempfile::tempdir().expect("tempdir");
    std::fs::write(outside.path().join("leak.typ"), "#let leaked = [SECRET]\n").expect("write");
    std::os::unix::fs::symlink(
        outside.path().join("leak.typ"),
        package.join("templates/leak.typ"),
    )
    .expect("link");
    std::fs::write(
        package.join("templates/page.typ"),
        "#import \"leak.typ\": leaked\n#let page(data, body) = leaked\n",
    )
    .expect("write");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    let out = site.run_with(
        &["build"],
        &[
            ("HOME", &home.display().to_string()),
            (
                "XDG_DATA_HOME",
                &home.join(".local/share").display().to_string(),
            ),
        ],
    );

    assert!(!out.status.success(), "the link out was followed");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("leak.typ"), "{stderr}");
    assert!(!site.exists("public/index.html"));
}

/// A marker written by hand reaches nothing a `read()` could not.
#[test]
fn a_hand_written_image_marker_cannot_name_an_unlisted_file() {
    let marker = "html.elem(\"img\", attrs: (src: \"baudelaire:asset:secret.txt\"))";
    let message = format!("{:?}", reading(marker, "").build_error());
    assert!(message.contains("secret.txt"), "{message}");
    assert!(message.contains("paths { include }"), "{message}");
}

/// A mounted package theme's pictures resolve through the mount, both an
/// `image()` and an inlined `svg()`; the markers name a path under the mount
/// that exists on no disk.
#[test]
#[cfg(all(unix, feature = "images"))]
fn a_package_themes_images_resolve_through_its_mount() {
    let site = Site::with(
        r#"
        site "T"
        url "https://example.net"
        theme "@local/plume:0.1.0"
        paths { content "content"; dist "public" }
        assets { images { extract #true } }
        "#,
    );
    let home = site.path("home");
    let package = home.join(".local/share/typst/packages/local/plume/0.1.0");
    let write = |rel: &str, contents: &[u8]| {
        let path = package.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, contents).expect("write");
    };
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(2, 2))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("encode");
    write(
        "typst.toml",
        b"[package]\nname = \"plume\"\nversion = \"0.1.0\"\nentrypoint = \"lib.typ\"\n",
    );
    write("lib.typ", b"#let marker = 1\n");
    write(
        "templates/page.typ",
        b"#import \"/.baudelaire/site/html.typ\": svg\n\
          #let page(data, body) = [#image(\"../assets/x.png\") #svg(\"/.baudelaire/theme/assets/i.svg\")]\n",
    );
    write("assets/x.png", png.get_ref());
    write(
        "assets/i.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle cx=\"1\" cy=\"1\" r=\"1\"/></svg>",
    );
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", template: \"page.typ\",)\nHello.\n",
    );

    let out = site.run_with(
        &["build"],
        &[
            ("HOME", &home.display().to_string()),
            (
                "XDG_DATA_HOME",
                &home.join(".local/share").display().to_string(),
            ),
        ],
    );
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = site.output("index.html");
    assert!(html.contains("<circle"), "the icon was inlined: {html}");
    assert!(
        html.contains("src=\"/assets/"),
        "the picture was externalized: {html}"
    );
}

/// A theme from a directory on disk: copied in, recorded, and brought forward
/// from the same directory on the next update.
#[test]
#[cfg(feature = "themes")]
fn a_theme_is_installed_from_a_directory_and_updated_from_it() {
    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    site.write("elsewhere/plume/templates/page.typ", "#let page = 1\n");
    site.write("elsewhere/plume/theme.kdl", "lang \"fr\"\n");

    let out = site.run(&["theme", "add", "./elsewhere/plume"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(site.read("themes/plume/theme.kdl"), "lang \"fr\"\n");
    assert!(site.exists("themes/plume/.baudelaire-lock.json"));

    // The record says where it came from, so `update` needs no second telling.
    site.write("elsewhere/plume/templates/page.typ", "#let page = 2\n");
    assert!(site.run(&["theme", "update", "plume"]).status.success());
    assert_eq!(
        site.read("themes/plume/templates/page.typ"),
        "#let page = 2\n"
    );
}

/// A theme from an archive, one directory down in a project that holds more
/// than one.
///
/// Served in-process, since none of the download, unwrapping, narrowing or
/// record cares which host the URL names.
#[test]
#[cfg(all(feature = "themes", unix))]
fn a_theme_is_fetched_out_of_an_archive_at_a_url() {
    use std::process::Command;

    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    // The shape a forge packs: everything inside one `<name>-<ref>/` directory.
    site.write(
        "packed/plume-1.0.0/themes/plume/templates/page.typ",
        "#let page = 1\n",
    );
    site.write("packed/plume-1.0.0/themes/plume/theme.kdl", "lang \"fr\"\n");
    site.write(
        "packed/plume-1.0.0/README.md",
        "a project with a theme in it\n",
    );
    let tarball = site.path("plume-1.0.0.tar.gz");
    let tarred = Command::new("tar")
        .args(["-czf", &tarball.display().to_string(), "plume-1.0.0"])
        .current_dir(site.path("packed"))
        .status()
        .expect("run tar");
    assert!(tarred.success());

    let served = std::fs::read(&tarball).expect("read");
    let host = tiny_http::Server::http("127.0.0.1:0").expect("serve");
    let port = host.server_addr().to_ip().expect("ip").port();
    let serving = std::thread::spawn(move || {
        if let Ok(request) = host.recv() {
            let _ = request.respond(tiny_http::Response::from_data(served));
        }
    });

    let url = format!("http://127.0.0.1:{port}/plume-1.0.0.tar.gz");
    let out = site.run(&["theme", "add", &url, "--subdir", "themes/plume"]);
    let _ = serving.join();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    assert_eq!(site.read("themes/plume/theme.kdl"), "lang \"fr\"\n");
    assert!(!site.exists("themes/plume/README.md"));
    assert!(!site.exists("themes/plume/themes"));

    let lock = site.read("themes/plume/.baudelaire-lock.json");
    assert!(lock.contains("\"source\": \"archive\""), "{lock}");
    assert!(lock.contains("\"subdir\": \"themes/plume\""), "{lock}");
    assert!(lock.contains(&url), "{lock}");
}

/// A theme fetched from elsewhere is one this project has, and `list` says so.
#[test]
#[cfg(feature = "themes")]
fn list_reports_a_theme_the_binary_does_not_carry() {
    let site = Site::with("site \"T\"\nurl \"https://example.com\"\n");
    site.write("elsewhere/plume/templates/page.typ", "#let page = 1\n");
    assert!(
        site.run(&["theme", "add", "./elsewhere/plume"])
            .status
            .success()
    );

    let out = site.run(&["theme", "list"]);
    let listed = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{listed}");
    assert!(listed.contains("plume"), "the copy is listed: {listed}");
    assert!(
        listed.contains("themes/plume"),
        "with where it is: {listed}"
    );
    assert!(
        listed.contains("elsewhere/plume"),
        "and where it came from: {listed}"
    );
}
