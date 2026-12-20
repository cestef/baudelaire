//! Font directories named by the environment, the way typst-cli reads them.

use crate::common::{CONFIG, Site};

/// A public-domain face no build embeds and no test machine is assumed to have.
const FACE: &[u8] = include_bytes!("../fixtures/fonts/Tuffy.ttf");

#[test]
fn a_face_is_found_in_a_directory_the_environment_lists() {
    let site = Site::with(&format!(
        "{CONFIG}typst {{\n  fonts {{\n    system #false\n  }}\n}}\n"
    ));
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\",)\n#html.frame(text(font: \"Tuffy\", fallback: false)[A])\n",
    );
    let dir = site.path("faces");
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("Tuffy.ttf"), FACE).expect("write");

    let missing = site.run_with(&["build"], &[("TYPST_FONT_PATHS", "")]);
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(
        stderr.contains("unknown font family"),
        "without the variable the face is unknown: {stderr}"
    );

    let list = std::env::join_paths([site.path("nowhere"), dir]).expect("join");
    let found = site.run_with(&["build"], &[("TYPST_FONT_PATHS", &list.to_string_lossy())]);
    let stderr = String::from_utf8_lossy(&found.stderr);
    assert!(found.status.success(), "build failed: {stderr}");
    assert!(
        !stderr.contains("unknown font family"),
        "a changed list invalidates the cache, and every listed directory is searched: {stderr}"
    );
}
