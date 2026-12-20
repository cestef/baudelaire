//! Package directories named by the environment, the way typst-cli reads them:
//! what a toolchain that prefetches packages (typix under Nix) relies on.

use std::process::Output;

use crate::common::Site;

/// A registry nothing listens on, so a package served from anywhere but disk
/// fails the build instead of quietly downloading.
const CONFIG: &str = "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\ntypst {\n  registry \"http://127.0.0.1:9\"\n}\n";

fn site(spec: &str, dir: &str) -> Site {
    let site = Site::with(CONFIG);
    site.write(
        &format!("{dir}/typst.toml"),
        "[package]\nname = \"marker\"\nversion = \"0.1.0\"\nentrypoint = \"lib.typ\"\n",
    );
    site.write(
        &format!("{dir}/lib.typ"),
        "#let marker = \"from the store\"\n",
    );
    site.write(
        "content/index.typ",
        &format!("#import \"{spec}\": marker\n#let frontmatter = (title: \"Home\",)\n#marker\n"),
    );
    site
}

fn build(site: &Site, env: &[(&str, &str)]) -> Output {
    let home = site.path("home").display().to_string();
    let isolated = [
        ("HOME", home.as_str()),
        ("XDG_CACHE_HOME", home.as_str()),
        ("XDG_DATA_HOME", home.as_str()),
        ("TYPST_PACKAGE_PATH", ""),
        ("TYPST_PACKAGE_CACHE_PATH", ""),
    ];
    site.run_with(&["build"], &[&isolated[..], env].concat())
}

#[test]
fn a_preview_package_is_served_from_the_cache_directory_the_environment_names() {
    let site = site("@preview/marker:0.1.0", "prefetched/preview/marker/0.1.0");
    let cache = site.path("prefetched").display().to_string();

    assert!(
        !build(&site, &[]).status.success(),
        "without the variable the package is not on disk, and the registry is unreachable"
    );

    let out = build(&site, &[("TYPST_PACKAGE_CACHE_PATH", &cache)]);
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(site.output("index.html").contains("from the store"));
}

#[test]
fn a_local_package_is_served_from_the_data_directory_the_environment_names() {
    let site = site("@local/marker:0.1.0", "installed/local/marker/0.1.0");
    assert!(!build(&site, &[]).status.success());

    let out = build(&site, &[("TYPST_PACKAGE_PATH", "installed")]);
    assert!(
        out.status.success(),
        "a relative directory resolves against the working directory: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(site.output("index.html").contains("from the store"));
}
