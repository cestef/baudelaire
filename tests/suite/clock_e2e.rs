//! `SOURCE_DATE_EPOCH`, the reproducible-builds clock typst-cli also reads, and
//! how a variable that is set but not unicode is reported.

use crate::common::{CONFIG, Site};

/// 1980-01-01, what nixpkgs exports to every build that sets nothing else.
const NIX: &str = "315532800";

fn site() -> Site {
    let site = Site::with(CONFIG);
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\", date: \"2020-06-01\",)\n\
         today=#datetime.today().display() input=#sys.inputs.baudelaire.date\n",
    );
    site
}

#[test]
fn the_epoch_fixes_the_displayed_date_but_not_what_is_published() {
    let site = site();

    let out = site.run_with(&["build"], &[("SOURCE_DATE_EPOCH", NIX)]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = site.output("index.html");
    assert!(html.contains("today=1980-01-01"), "{html}");
    assert!(html.contains("input=1980-01-01"), "{html}");
}

#[test]
fn without_the_epoch_the_date_is_today() {
    let site = site();

    let out = site.run_with(&["build"], &[("SOURCE_DATE_EPOCH", "")]);
    assert!(out.status.success());
    let html = site.output("index.html");
    assert!(!html.contains("1980-01-01"), "{html}");
}

#[test]
fn an_epoch_that_is_not_whole_seconds_fails_the_build() {
    let site = site();

    let out = site.run_with(&["build"], &[("SOURCE_DATE_EPOCH", "yesterday")]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("clock::epoch"), "{stderr}");
}

/// Not UTF-8, so a reader that took it for unset would quietly use the wall
/// clock, or a config default.
#[cfg(unix)]
fn garbled() -> &'static std::ffi::OsStr {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(b"19\xff80")
}

#[cfg(unix)]
#[test]
fn an_epoch_that_is_not_unicode_fails_the_build() {
    let site = site();

    let out = site.run_with(&["build"], &[("SOURCE_DATE_EPOCH", garbled())]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("env::unicode"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_config_variable_that_is_not_unicode_is_not_its_default() {
    let site = site();
    site.write(
        "config.kdl",
        "site \"${BAUDELAIRE_TEST_TITLE:-T}\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n",
    );

    let out = site.run_with(&["build"], &[("BAUDELAIRE_TEST_TITLE", garbled())]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("env::unicode"), "{stderr}");
}
