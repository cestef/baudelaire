//! End-to-end tests for incremental builds and dependency tracking.
//!
//! What stays here needs more than the site's own files: the cache's internals,
//! a site that moves on disk, a symlinked content tree, or the CLI's own logs.

use std::fs;

use crate::common::{CONFIG, Site, silent};
use baudelaire::engine::{Engine, Mode};

/// A static `_redirects` shadows the rules file, so the run writes a stub per
/// old path instead. Those are at destinations `claims()` cannot name, so a
/// second build that skipped the pass would let the sweep take them.
#[test]
fn a_shadowed_redirects_file_keeps_the_stubs_it_wrote_instead() {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  static \"static\"\n  dist \"public\"\n}\nredirects {\n  file #true\n  rules {\n    \"/old/\" \"/new/\"\n  }\n}\n",
    );
    site.write("static/_redirects", "# mine\n");
    site.write("content/new.typ", "#let frontmatter = (title: \"N\",)\nnew");

    site.stats();
    assert!(site.exists("public/old/index.html"), "the stub is written");

    site.stats();
    assert!(
        site.exists("public/old/index.html"),
        "and a second build does not sweep it away"
    );
}

/// A markdown page with no template compiles its lowered body alone, so the
/// frontmatter the render pass reads reaches the compile through nothing the
/// body would carry.
#[test]
#[cfg(feature = "markdown")]
fn a_templateless_markdown_page_rebuilds_when_only_its_frontmatter_changes() {
    let site = Site::with(CONFIG);
    site.write(
        "content/notes/a.md",
        "---\ntitle: A\ndescription: before\n---\n# Hi\n",
    );
    site.stats();
    assert!(
        site.read("public/notes/a/index.html").contains("before"),
        "{}",
        site.read("public/notes/a/index.html")
    );

    site.write(
        "content/notes/a.md",
        "---\ntitle: A\ndescription: after\n---\n# Hi\n",
    );
    let stats = site.stats();

    assert_eq!(stats.cached, 0, "the frontmatter changed");
    assert!(
        site.read("public/notes/a/index.html").contains("after"),
        "{}",
        site.read("public/notes/a/index.html")
    );
}

/// The dev server keeps one engine across rebuilds, so the world it compiles in
/// outlives a build. Every file it loaded is marked stale before each build; a
/// world that answered from the copy it first read would serve the page before
/// the edit.
#[test]
fn a_second_build_on_one_engine_reads_what_changed() {
    let site = Site::with(CONFIG);
    site.write(
        "templates/post.typ",
        "#let post(page, body) = [chrome: #body]",
    );
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\", template: \"post.typ\")\nbefore",
    );

    let engine = Engine::new(site.config(), Mode::Serve).expect("engine");
    engine.build(&silent()).expect("first build");
    assert!(site.read("public/posts/a/index.html").contains("before"));

    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\", template: \"post.typ\")\nafter",
    );
    site.write(
        "templates/post.typ",
        "#let post(page, body) = [rebuilt: #body]",
    );
    engine.build(&silent()).expect("second build");

    let html = site.read("public/posts/a/index.html");
    assert!(html.contains("after"), "the page's own edit: {html}");
    assert!(html.contains("rebuilt"), "its template's edit: {html}");
}

#[test]
fn corrupt_manifest_warns_and_rebuilds() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.build();

    site.write(".baudelaire/cache/manifest.json", "{ not valid json");
    let out = site.run(&["build", "-v"]);
    assert!(
        out.status.success(),
        "build should self-heal past a corrupt manifest: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        logs.contains("unreadable cache manifest"),
        "expected a warning: {logs}"
    );
}

#[test]
fn retitling_invalidates_taxonomy_listing() {
    // A term listing embeds member titles; the index carries per-term counts.
    let site = Site::with(CONFIG);
    site.write(
        "config.kdl",
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n\\\ncontent {\n  taxonomies {\n    tags { listing }\n  }\n}\n",
    );
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\", tags: (\"x\",),)\nalpha",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", tags: (\"x\",),)\nbeta",
    );
    site.stats();

    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"AA\", tags: (\"x\",),)\nalpha",
    );
    let stats = site.stats();

    assert!(
        site.output("tags/x/index.html").contains("AA"),
        "term listing did not pick up the new title"
    );
    // a and the `tags/x` listing rebuild; `tags/index` and b stay cached.
    assert_eq!((stats.pages, stats.cached), (4, 2));
}

#[test]
fn changing_a_slug_updates_links_from_cached_pages() {
    // b's permalink is resolved into a's HTML at render time, a dependency the
    // per-page tracker cannot see: typst never reads b.typ.
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"b.typ\")[to b]",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", slug: \"b\",)\nbeta",
    );
    site.stats();
    assert!(
        site.output("posts/a/index.html").contains("/posts/b/"),
        "a's link should resolve to b's permalink"
    );

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", slug: \"bee\",)\nbeta",
    );
    site.stats();

    let a = site.output("posts/a/index.html");
    assert!(
        a.contains("/posts/bee/"),
        "a's link was not updated to b's new slug: {a}"
    );
    assert!(
        !a.contains("/posts/b/\""),
        "a still serves b's stale permalink: {a}"
    );
}

#[test]
fn a_permalink_change_rebuilds_only_the_pages_that_link_to_it() {
    // c links to nobody, so keying the whole page-to-permalink map into the
    // fingerprint would rebuild it too.
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"b.typ\")[to b]",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", slug: \"b\",)\nbeta",
    );
    site.write(
        "content/posts/c.typ",
        "#let frontmatter = (title: \"C\",)\ngamma",
    );
    site.stats();

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", slug: \"bee\",)\nbeta",
    );
    let stats = site.stats();

    // b recompiled and a with it, its link having moved; c by neither.
    assert_eq!((stats.pages, stats.cached), (3, 1));
    assert!(
        site.output("posts/a/index.html").contains("/posts/bee/"),
        "a's link should follow b"
    );
}

#[test]
fn a_link_to_a_page_that_does_not_exist_yet_resolves_when_it_appears() {
    // The negative dependency: `a` records "nothing sits at b.typ". A dangling
    // link is an error under the default `check { links }`, hence the opt-out.
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\ncheck {\n  links \"warn\"\n}\n",
    );
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"b.typ\")[to b]",
    );
    site.stats();
    assert!(
        !site.output("posts/a/index.html").contains("/posts/b/"),
        "b does not exist yet, so nothing should resolve"
    );

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\",)\nbeta",
    );
    let stats = site.stats();

    assert_eq!(stats.cached, 0, "a must recompile now that b exists");
    assert!(
        site.output("posts/a/index.html").contains("/posts/b/"),
        "a's link should resolve once b appears: {}",
        site.output("posts/a/index.html")
    );
}

#[test]
#[cfg(unix)]
fn a_link_resolves_when_its_target_appears_under_a_symlinked_content_dir() {
    // The same negative dependency under a symlinked content subtree: a page
    // that exists canonicalizes to its real location, while a probe at one that
    // does not keeps the path as walked, so both have to key the same way.
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\ncheck {\n  links \"warn\"\n}\n",
    );
    fs::create_dir_all(site.path("vault/posts")).unwrap();
    fs::create_dir_all(site.path("content")).unwrap();
    std::os::unix::fs::symlink(site.path("vault/posts"), site.path("content/posts")).unwrap();

    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"b.typ\")[to b]",
    );
    site.stats();
    assert!(
        !site.output("posts/a/index.html").contains("/posts/b/"),
        "b does not exist yet, so nothing should resolve"
    );

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\",)\nbeta",
    );
    let stats = site.stats();

    assert_eq!(stats.cached, 0, "a must recompile now that b exists");
    assert!(
        site.output("posts/a/index.html").contains("/posts/b/"),
        "a's link should resolve once b appears: {}",
        site.output("posts/a/index.html")
    );
}

#[test]
fn a_link_that_falls_through_to_the_base_page_rebuilds_when_an_edition_appears() {
    // A link probes the reader's own edition first and falls through to the
    // target as written, which is only correct while that edition is absent.
    let site = Site::with(
        "site \"T\"\nlang \"en\"\nlanguages {\n  fr { name \"Français\" }\n}\npaths { content \"content\"; dist \"public\" }\n",
    );
    site.write(
        "content/posts/a.fr.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"b.typ\")[vers b]",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\",)\nbeta",
    );
    site.stats();

    site.write(
        "content/posts/b.fr.typ",
        "#let frontmatter = (title: \"B\",)\nbeta en francais",
    );
    site.stats();

    let a = site.output("fr/posts/a/index.html");
    assert!(
        a.contains("/fr/posts/b/"),
        "a's link should follow the French edition once it exists: {a}"
    );
}

/// A site whose pages all render through `layout.typ`. `head` is prepended to
/// the template at file scope (for imports) and `extra` goes inside the layout
/// function's block, where the file is already in code mode.
fn templated(head: &str, extra: &str) -> Site {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n  templates \"templates\"\n}\n",
    );
    site.write(
        "templates/layout.typ",
        &format!("{head}#let layout(page, body) = {{\n  body\n{extra}\n}}\n"),
    );
    // Five, so the page retitled below has pages that are *not* its prev/next
    // neighbours, which rebuild for their pager links whatever happens.
    for (name, title) in [("a", "A"), ("b", "B"), ("c", "C"), ("d", "D"), ("e", "E")] {
        site.write(
            &format!("content/posts/{name}.typ"),
            &format!("#let frontmatter = (title: \"{title}\", template: \"layout.typ\",)\n{name}"),
        );
    }
    site
}

#[test]
fn retitling_leaves_pages_whose_template_ignores_the_section_tree_cached() {
    let site = templated("", "");
    site.stats();

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B2\", template: \"layout.typ\",)\nb",
    );
    let stats = site.stats();

    // b recompiled, and its prev/next neighbours a and c with it; d and e read
    // nothing that moved.
    assert_eq!((stats.pages, stats.cached), (5, 2));
}

#[test]
fn a_template_that_imports_the_section_tree_rebuilds_when_a_title_changes() {
    let site = templated(
        "#import \"/.baudelaire/site/sections.typ\": sections\n",
        "  [#sections(page.lang).len()]",
    );
    site.stats();
    assert!(
        site.output("posts/a/index.html").contains('1'),
        "the tree should reach the template: {}",
        site.output("posts/a/index.html")
    );

    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B2\", template: \"layout.typ\",)\nb",
    );
    let stats = site.stats();

    assert_eq!(
        stats.cached, 0,
        "every page renders the retitled page's nav"
    );
}

#[test]
fn the_generated_section_tree_is_written_before_the_first_compile() {
    let site = templated(
        "#import \"/.baudelaire/site/sections.typ\": sections\n",
        "  [#sections(page.lang).len()]",
    );

    let stats = site.stats();

    assert_eq!(stats.pages, 5);
    // Served from a real file, which is what puts it in the importing page's
    // dependency set.
    assert!(site.exists(".baudelaire/site/sections.typ"));
    // Beside it, the in-memory modules, written for an editor to resolve.
    assert!(site.exists(".baudelaire/site/html.typ"));
}

#[test]
fn editing_an_embedded_asset_invalidates_the_page() {
    // `embed` inlines asset bytes at render time, and typst never reads them,
    // so the per-page tracker is blind to them.
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n  assets \"assets\"\n}\n\\\nhtml {\n  embed #true\n}\n",
    );
    site.write("assets/note.svg", "<svg>ONE</svg>");
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#html.elem(\"img\", attrs: (src: \"/assets/note.svg\"))",
    );
    site.stats();
    let first = site.output("posts/a/index.html");
    assert!(
        first.contains("data:image/svg"),
        "asset should be inlined: {first}"
    );

    site.write("assets/note.svg", "<svg>TWO</svg>");
    let stats = site.stats();

    assert_eq!(
        stats.cached, 0,
        "page must rebuild when its embedded asset changes"
    );
    assert_ne!(
        first,
        site.output("posts/a/index.html"),
        "inlined asset was not refreshed"
    );
}

#[test]
fn discovery_cache_persisted_and_reused() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\", summary: \"hello\",)\nalpha",
    );
    site.stats();
    assert!(
        site.exists(".baudelaire/cache/discovery.json"),
        "discovery manifest should be written"
    );

    let before = site.output("posts/a/index.html");
    site.stats();
    assert_eq!(before, site.output("posts/a/index.html"));
}

#[test]
fn frontmatter_from_import_invalidated_on_dep_change() {
    // The cached frontmatter depends on the module it read its title from.
    let site = Site::with(
        "site \"T\"\ncontent {\n  collections {\n    posts { template \"post.typ\" }\n  }\n}\npaths { include \"titles.typ\" }\n",
    );
    site.write(
        "templates/post.typ",
        "#let post(page, body) = html.elem(\"body\", page.frontmatter.title)\n",
    );
    site.write("titles.typ", "#let title = \"FIRST\"");
    site.write(
        "content/posts/a.typ",
        "#import \"/titles.typ\": title\n#let frontmatter = (title: title,)\nbody",
    );
    site.stats();
    assert!(site.output("posts/a/index.html").contains("FIRST"));

    site.write("titles.typ", "#let title = \"SECOND\"");
    site.stats();
    assert!(
        site.output("posts/a/index.html").contains("SECOND"),
        "frontmatter dependency change did not propagate: the import was not \
         tracked as a discovery-cache dependency"
    );
}

#[test]
fn no_cache_flag_forces_full_rebuild() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.build();
    let warm = site.build();
    // The flag is a `build` option, not a global one.
    assert!(
        warm.contains("cached"),
        "cache not warm to begin with: {warm}"
    );

    let out = site.run(&["build", "--no-cache", "-v"]);
    let logs = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "no-cache build failed: {logs}");
    // The summary omits the cached count when it is zero.
    assert!(
        !logs.contains("cached"),
        "no-cache must rebuild everything: {logs}"
    );
}

/// A blob whose bytes no longer match its own content address is a miss, and
/// the build must repair it rather than skip a write it still references.
#[test]
fn a_corrupt_blob_is_rewritten_not_missed_forever() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.stats();

    // Corrupt the one stored blob, leaving its content-addressed name intact.
    let objects = site.path(".baudelaire/cache/objects");
    let shard = fs::read_dir(&objects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let blob = fs::read_dir(&shard)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(&blob, "<html>tampered</html>").unwrap();

    let repaired = site.stats();
    assert_eq!(repaired.cached, 0, "a corrupt blob must be a miss");

    let healed = site.stats();
    assert_eq!(healed.cached, 1, "the rebuild did not repair the blob");
    assert!(site.output("posts/a/index.html").contains("alpha"));
}

/// A warm cache must survive the site moving on disk, so manifest keys are
/// stored relative to the project root.
#[test]
fn a_warm_cache_survives_the_site_moving() {
    fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let (src, dst) = (entry.path(), to.join(entry.file_name()));
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&src, &dst);
            } else {
                fs::copy(&src, &dst).unwrap();
            }
        }
    }

    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\",)\nbeta",
    );
    site.build();

    let moved = tempfile::tempdir().unwrap();
    let root = moved.path().join("elsewhere");
    copy_tree(&site.root, &root);

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_baudelaire"))
        .args(["build", "-v"])
        .current_dir(&root)
        .output()
        .expect("run binary");
    let logs = String::from_utf8_lossy(&out.stderr);

    assert!(out.status.success(), "build failed after move: {logs}");
    assert!(
        logs.contains("2 cached"),
        "cache did not survive the move: {logs}"
    );
}

/// The link graph is built from what an *author* wrote, so a page records the
/// pages its own content points at and nothing its layout does: a nav would
/// otherwise make every page a neighbour of every other.
#[test]
fn a_page_records_its_own_links_and_not_its_layout_s() {
    let site = Site::with(
        "site \"T\"\nlinks {\n  backlinks #true\n}\npaths {\n  content \"content\"\n  templates \"templates\"\n  dist \"public\"\n}\n",
    );
    site.write(
        "templates/post.typ",
        "#let post(page, body) = html.elem(\"main\", \
         link(\"/content/posts/a.typ\")[home] + body)\n",
    );
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\", template: \"post.typ\",)\n\
         #link(\"b.typ#install\")[b] #link(\"b.typ\")[again] #link(\"a.typ\")[self]",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\", template: \"post.typ\",)\n= Install\nbeta",
    );
    site.stats();

    let manifest = site.read(".baudelaire/cache/manifest.json");
    let entries: serde_json::Value = serde_json::from_str(&manifest).expect("manifest parses");
    let outbound = |page: &str| {
        entries["pages"][format!("content/posts/{page}.typ")]["outputs"]["outbound"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    // Each distinct link is an edge, section and all; a link to itself is not.
    assert_eq!(
        outbound("a"),
        ["/posts/b/", "/posts/b/#install"],
        "{manifest}"
    );
    // The one link in b's markup is its layout's.
    assert!(outbound("b").is_empty(), "{manifest}");
}

/// Frontmatter derived from a build input the file tracker cannot see (a git
/// hash, the clock) re-derives when that input changes.
///
/// Discovery stores the extracted frontmatter against the files the evaluation
/// read, so a value that is not a file has to be recorded on its own.
#[test]
fn frontmatter_derived_from_build_metadata_re_derives_when_it_changes() {
    let site = Site::with(CONFIG);
    site.git(&["init", "-q"]);
    site.git(&["commit", "-q", "--allow-empty", "-m", "one"]);
    site.write(
        "content/reader.typ",
        "#let commit = sys.inputs.baudelaire.at(\"git\", default: (:)).at(\"hash\", default: \"none\")\n\
         #let frontmatter = (title: \"At \" + commit,)\nbody",
    );
    site.stats();

    // The body is fixed, so every difference below is the derived title.
    let before = site.output("reader/index.html");
    assert!(!before.contains("At none"), "no commit hash: {before}");

    // The derived value changes, and no file does.
    site.git(&["commit", "-q", "--allow-empty", "-m", "two"]);
    site.stats();

    assert_ne!(
        site.output("reader/index.html"),
        before,
        "the page still names the first commit"
    );
}

/// An asset the inliner could not read is still something the page consulted.
///
/// With `fingerprint` off, nothing else records the reference: the asset map
/// holds only the files whose name changed.
#[test]
fn an_embedded_asset_that_was_missing_is_inlined_once_it_appears() {
    let site = Site::with(
        "site \"T\"\nhtml {\n  embed #true\n}\npaths {\n  content \"content\"\n  dist \"public\"\n  assets \"assets\"\n}\n",
    );
    site.write("assets/keep.css", "body { color: red }\n");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\n\
         #html.elem(\"img\", attrs: (src: \"/assets/logo.svg\", alt: \"\"))",
    );
    site.stats();
    assert!(
        site.output("index.html").contains("/assets/logo.svg"),
        "a missing asset stays a plain reference"
    );

    site.write(
        "assets/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    );
    let stats = site.stats();

    assert_eq!(stats.cached, 0, "the page must not be a cache hit");
    assert!(
        site.output("index.html")
            .contains("data:image/svg+xml;base64,"),
        "the asset appeared and was not inlined: {}",
        site.output("index.html")
    );
}

/// A link an author wrote as a URL is an edge of the link graph too, so the
/// page writing it depends on whether the site serves anything there.
#[test]
fn a_url_link_to_a_page_that_does_not_exist_yet_invalidates_when_it_does() {
    let site = Site::with(
        "site \"T\"\nlinks {\n  backlinks #true\n}\npaths {\n  content \"content\"\n  dist \"public\"\n}\n",
    );
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\n#link(\"/guide/\")[the guide]",
    );
    site.stats();

    let probed = |manifest: &str| -> serde_json::Value {
        let entries: serde_json::Value = serde_json::from_str(manifest).expect("manifest parses");
        entries["pages"]["content/posts/a.typ"]["urls"]["/guide/"].clone()
    };
    let outbound = |manifest: &str| -> Vec<serde_json::Value> {
        let entries: serde_json::Value = serde_json::from_str(manifest).expect("manifest parses");
        entries["pages"]["content/posts/a.typ"]["outputs"]["outbound"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };

    // Nothing is served there yet, and that answer is the dependency.
    let manifest = site.read(".baudelaire/cache/manifest.json");
    assert_eq!(probed(&manifest), serde_json::json!(false), "{manifest}");
    assert!(outbound(&manifest).is_empty(), "{manifest}");

    // `a.typ` is untouched and no other probe it recorded has moved.
    site.write(
        "content/guide.typ",
        "#let frontmatter = (title: \"Guide\",)\nhere",
    );
    let stats = site.stats();
    assert_eq!(stats.cached, 0, "the linker must not be a cache hit");

    let manifest = site.read(".baudelaire/cache/manifest.json");
    assert_eq!(probed(&manifest), serde_json::json!(true), "{manifest}");
    assert_eq!(outbound(&manifest), ["/guide/"], "{manifest}");
}

/// `datetime.today()` goes through the `World`, which records `source`/`file`
/// only, so it is recorded as a read of `sys.inputs.baudelaire.date` instead.
#[test]
fn a_page_reading_the_clock_records_the_date_as_a_dependency() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/clock.typ",
        "#let frontmatter = (title: \"C\",)\n#datetime.today().year()",
    );
    site.write(
        "content/posts/plain.typ",
        "#let frontmatter = (title: \"P\",)\nno clock here",
    );
    site.stats();

    let manifest = site.read(".baudelaire/cache/manifest.json");
    let entries: serde_json::Value = serde_json::from_str(&manifest).expect("manifest parses");
    let meta = |page: &str| {
        entries["pages"][format!("content/posts/{page}.typ")]["meta"]
            .as_object()
            .cloned()
            .unwrap_or_default()
    };
    assert!(
        meta("clock").contains_key("sys.inputs.baudelaire.date"),
        "clock read not recorded: {manifest}"
    );
    assert!(
        !meta("plain").contains_key("sys.inputs.baudelaire.date"),
        "a page that never asks for the date must not depend on it: {manifest}"
    );
}

#[test]
fn renamed_page_prunes_the_old_permalink() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/old.typ",
        "#let frontmatter = (title: \"P\",)\nbody",
    );
    site.stats();
    assert!(site.exists("public/posts/old/index.html"));

    fs::rename(
        site.path("content/posts/old.typ"),
        site.path("content/posts/new.typ"),
    )
    .unwrap();
    site.stats();
    assert!(
        site.exists("public/posts/new/index.html"),
        "renamed page's new output missing"
    );
    assert!(
        !site.exists("public/posts/old/index.html"),
        "old permalink was not pruned after rename"
    );
}

#[test]
fn dropped_taxonomy_term_prunes_its_index() {
    let config = format!("{CONFIG}content {{\n  taxonomies {{\n    tags {{ listing }}\n  }}\n}}\n");
    let site = Site::with(&config);
    site.write(
        "content/a.typ",
        "#let frontmatter = (title: \"A\", tags: (\"keep\", \"drop\"))\nhi",
    );
    site.stats();
    assert!(site.exists("public/tags/keep/index.html"));
    assert!(site.exists("public/tags/drop/index.html"));

    site.write(
        "content/a.typ",
        "#let frontmatter = (title: \"A\", tags: (\"keep\",))\nhi",
    );
    site.stats();
    assert!(
        site.exists("public/tags/keep/index.html"),
        "surviving term wrongly pruned"
    );
    assert!(
        !site.exists("public/tags/drop/index.html"),
        "orphaned taxonomy term page was not pruned"
    );
}

#[test]
fn changed_site_url_refreshes_canonical_on_rebuild() {
    // The base `url` is a config change only the render pass sees.
    let base = "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n";
    let site = Site::with(&format!("{base}url \"https://one.example\"\n"));
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.stats();
    assert!(
        site.output("posts/a/index.html")
            .contains("https://one.example/posts/a/"),
        "first build did not emit the configured canonical"
    );

    site.write(
        "config.kdl",
        &format!("{base}url \"https://two.example\"\n"),
    );
    site.stats();
    let html = site.output("posts/a/index.html");
    assert!(
        html.contains("https://two.example/posts/a/"),
        "canonical did not update after the url changed: cache served stale meta"
    );
    assert!(
        !html.contains("https://one.example"),
        "stale canonical from the old url survived the rebuild"
    );
}

#[test]
fn pruning_spares_assets_and_static_files() {
    let site = Site::with(CONFIG);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.write("assets/app.css", "body{color:red}");
    site.write("static/CNAME", "example.com");
    site.stats();
    assert!(
        site.exists("public/CNAME"),
        "static file missing after build"
    );
    assert!(!site.files("public/assets").is_empty(), "asset missing");

    site.stats();
    assert!(
        site.exists("public/CNAME"),
        "static passthrough wrongly pruned"
    );
    assert!(
        !site.files("public/assets").is_empty(),
        "asset tree wrongly pruned"
    );
}

#[test]
fn clean_false_disables_pruning() {
    let config = "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nprune #false\n";
    let site = Site::with(config);
    site.write(
        "content/posts/a.typ",
        "#let frontmatter = (title: \"A\",)\nalpha",
    );
    site.write(
        "content/posts/b.typ",
        "#let frontmatter = (title: \"B\",)\nbeta",
    );
    site.stats();
    assert!(site.exists("public/posts/b/index.html"));

    fs::remove_file(site.path("content/posts/b.typ")).unwrap();
    site.stats();
    assert!(
        site.exists("public/posts/b/index.html"),
        "clean #false must leave orphaned outputs in place"
    );
}

#[test]
fn flat_urls_still_prune_on_rename() {
    let config = "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nlinks {\n  style \"flat\"\n}\n";
    let site = Site::with(config);
    site.write(
        "content/posts/old.typ",
        "#let frontmatter = (title: \"P\",)\nbody",
    );
    site.stats();
    assert!(site.exists("public/posts/old.html"));

    fs::rename(
        site.path("content/posts/old.typ"),
        site.path("content/posts/new.typ"),
    )
    .unwrap();
    site.stats();
    assert!(
        site.exists("public/posts/new.html"),
        "new flat output missing"
    );
    assert!(
        !site.exists("public/posts/old.html"),
        "old flat output not pruned"
    );
}

#[test]
fn metadata_change_rebuilds_only_the_pages_that_read_it() {
    // Build metadata is not in the manifest fingerprint, so nothing here
    // forces a whole-site rebuild.
    let site = Site::with(CONFIG);
    site.git(&["init", "-q"]);
    site.git(&["commit", "-q", "--allow-empty", "-m", "one"]);

    site.write(
        "content/reader.typ",
        "#let frontmatter = (title: \"R\",)\n\
         commit #sys.inputs.baudelaire.at(\"git\", default: (:)).at(\"hash\", default: \"none\")",
    );
    site.write(
        "content/plain.typ",
        "#let frontmatter = (title: \"P\",)\njust text",
    );

    site.stats();
    let reader_before = site.output("reader/index.html");
    assert!(
        !reader_before.contains("none"),
        "the reader page should display the real commit hash: {reader_before}"
    );

    let unchanged = site.stats();
    assert_eq!(
        (unchanged.pages, unchanged.cached),
        (2, 2),
        "an unchanged rebuild must reuse both pages"
    );

    // A new commit changes only git.hash, and no page source.
    site.git(&["commit", "-q", "--allow-empty", "-m", "two"]);
    let after = site.stats();

    assert_eq!(
        (after.pages, after.cached),
        (2, 1),
        "exactly the metadata reader should rebuild"
    );
    assert_ne!(
        reader_before,
        site.output("reader/index.html"),
        "the reader page must show the new commit hash after a rebuild"
    );
}

/// The cache stays portable when `content` is not a direct child of the
/// project root.
#[test]
fn a_nested_content_dir_keeps_the_cache_portable() {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"src/content\"\n  templates \"templates\"\n  dist \"public\"\n}\n",
    );
    site.write(
        "templates/post.typ",
        "#let post(page, body) = html.elem(\"main\", body)\n",
    );
    site.write(
        "src/content/posts/a.typ",
        "#let frontmatter = (title: \"A\", template: \"post.typ\",)\nalpha",
    );
    site.stats();

    let manifest = site.read(".baudelaire/cache/manifest.json");
    assert!(
        !manifest.contains(site.root.to_str().expect("utf-8 tempdir")),
        "manifest stored an absolute project path: {manifest}"
    );
    assert!(manifest.contains("src/content/posts/a.typ"), "{manifest}");
    assert!(manifest.contains("templates/post.typ"), "{manifest}");
}

/// A page depends on the assets it actually references, not on the whole
/// request-to-served map.
#[test]
#[cfg(feature = "css")]
fn changing_an_asset_leaves_pages_that_do_not_reference_it_cached() {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n  assets \"assets\"\n}\nassets {\n  fingerprint #true\n}\n",
    );
    site.write("assets/used.css", "body{color:red}");
    site.write("assets/spare.css", "body{color:blue}");
    site.write(
        "content/uses.typ",
        "#let frontmatter = (title: \"Uses\",)\n#html.elem(\"link\", attrs: (rel: \"stylesheet\", href: \"/assets/used.css\"))",
    );
    site.write(
        "content/plain.typ",
        "#let frontmatter = (title: \"Plain\",)\nnothing linked here",
    );
    site.stats();

    // Only the unreferenced asset changes, so only its (hashed) name moves.
    site.write("assets/spare.css", "body{color:green}");
    let stats = site.stats();

    assert_eq!(
        (stats.pages, stats.cached),
        (2, 2),
        "neither page references the changed asset"
    );

    site.write("assets/used.css", "body{color:black}");
    let stats = site.stats();
    assert_eq!(
        (stats.pages, stats.cached),
        (2, 1),
        "only the referencing page depends on the asset that moved"
    );
}

/// A reference to an asset that is not there records that it was absent, so
/// the page picks up the real URL once the asset appears.
#[test]
#[cfg(feature = "css")]
fn a_reference_to_an_asset_that_appears_later_invalidates_the_page() {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n  assets \"assets\"\n}\nassets {\n  fingerprint #true\n}\n",
    );
    site.write("assets/present.css", "body{color:red}");
    site.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\n#html.elem(\"link\", attrs: (rel: \"stylesheet\", href: \"/assets/later.css\"))",
    );
    site.stats();
    assert!(
        site.output("index.html").contains("/assets/later.css"),
        "nothing is mapped there yet, so the reference stays as authored"
    );

    site.write("assets/later.css", "body{color:blue}");
    site.stats();

    let html = site.output("index.html");
    assert!(
        !html.contains("\"/assets/later.css\""),
        "the reference must follow the asset now that it exists: {html}"
    );
}

/// The complement of `editing_an_embedded_asset_invalidates_the_page`: the
/// bytes are the embedding page's dependency, so a page inlining nothing is
/// untouched by an asset edit.
#[test]
fn a_page_that_embeds_nothing_survives_an_asset_edit() {
    let site = Site::with(
        "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n  assets \"assets\"\n}\nhtml {\n  embed #true\n}\n",
    );
    site.write("assets/inlined.css", "body{color:red}");
    site.write(
        "content/embeds.typ",
        "#let frontmatter = (title: \"Embeds\",)\n#html.elem(\"link\", attrs: (rel: \"stylesheet\", href: \"/assets/inlined.css\"))",
    );
    site.write(
        "content/plain.typ",
        "#let frontmatter = (title: \"Plain\",)\nnothing inlined here",
    );
    site.stats();

    site.write("assets/inlined.css", "body{color:blue}");
    let stats = site.stats();

    assert_eq!(
        (stats.pages, stats.cached),
        (2, 1),
        "only the page carrying the bytes depends on them"
    );
    assert!(
        site.output("embeds/index.html").contains("data:text/css"),
        "the embedding page still inlines the asset"
    );
}
