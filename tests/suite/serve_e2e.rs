use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::common::{Serve, Site};

#[test]
fn serve_responds_with_page() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"
            site "Serve"
            paths {
                content "content"
                dist "public"
            }
            serve { open #false; }
        "#,
    );
    t.write(
        "content/posts/hello.typ",
        "#let frontmatter = (title: \"Hi\",)\nHello body",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, body) = srv.get("/posts/hello/");
    assert_eq!(code, 200);
    assert!(body.contains("Hello body"));
}

#[test]
fn serve_rejects_path_traversal() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    // `config.kdl` is a sibling of `dist`: inside the project root, outside
    // the served tree.
    let srv = Serve::start(&t, &["--no-watch"]);
    for attack in ["/../config.kdl", "/../../etc/hostname", "/..%2fconfig.kdl"] {
        let (code, body) = srv.get_raw(attack);
        assert_eq!(code, 404, "traversal {attack} not blocked: {body}");
        assert!(!body.contains("dist"), "leaked config via {attack}: {body}");
    }
}

/// The dev server is loopback-only, which a page on the public web reaches by
/// rebinding its own name to 127.0.0.1. The browser calls that same-origin, so
/// the `Host` it sends is the only thing that gives it away.
#[test]
fn serve_refuses_a_request_for_another_host() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, body) = srv.get_as_host("/", "attacker.example");
    assert_eq!(code, 421, "foreign host answered: {body}");
    assert!(!body.contains("home"), "leaked the page: {body}");

    let (code, body) = srv.get_as_host("/", &format!("localhost:{}", srv.port));
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("home"), "{body}");
}

#[test]
fn serve_404_for_missing() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, _) = srv.get("/nonexistent");
    assert_eq!(code, 404);
}

#[test]
fn serve_falls_back_to_the_site_404_page() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    t.write(
        "content/404.typ",
        "#let frontmatter = (title: \"Nope\",)\nnothing here, friend",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, body) = srv.get("/nonexistent");
    assert_eq!(code, 404);
    assert!(body.contains("nothing here, friend"), "{body}");
}

#[test]
fn serve_answers_inside_a_language_with_that_language_s_404() {
    // The build writes one not-found page per language, and a static host
    // picks by directory.
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        lang "en"
        languages {
            fr { name "Français" }
        }
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    t.write(
        "content/index.fr.typ",
        "#let frontmatter = (title: \"H\",)\naccueil",
    );
    t.write(
        "content/404.typ",
        "#let frontmatter = (title: \"Nope\",)\nnothing here, friend",
    );
    t.write(
        "content/404.fr.typ",
        "#let frontmatter = (title: \"Non\",)\nrien ici, mon ami",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, body) = srv.get("/fr/nonexistent");
    assert_eq!(code, 404);
    assert!(body.contains("rien ici"), "french 404 expected: {body}");
    let (code, body) = srv.get("/nonexistent");
    assert_eq!(code, 404);
    assert!(
        body.contains("nothing here"),
        "default 404 expected: {body}"
    );
}

#[test]
fn serve_sends_a_folder_to_its_trailing_slash() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/posts/hello.typ",
        "#let frontmatter = (title: \"Hi\",)\nbody",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, _) = srv.get("/posts/hello");
    assert_eq!(
        code, 301,
        "a page's relative links resolve against its folder"
    );
    let (code, _) = srv.get("/posts/hello/");
    assert_eq!(code, 200);
}

#[test]
fn live_reload_script_injected_only_when_watching() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );

    let srv = Serve::start(&t, &[]);
    let (_, body) = srv.get("/");
    assert!(
        body.contains("EventSource"),
        "reload client missing: {body}"
    );
    drop(srv);

    let srv = Serve::start(&t, &["--no-watch"]);
    let (_, body) = srv.get("/");
    assert!(
        !body.contains("EventSource"),
        "reload client should be absent: {body}"
    );
}

#[test]
fn sse_stream_pushes_reload_on_change() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nv1",
    );
    let srv = Serve::start(&t, &[]);

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write(
            "content/index.typ",
            &format!("#let frontmatter = (title: \"H\",)\nv{n}"),
        );
    });
    assert!(pushed, "no reload event pushed");
}

#[test]
fn a_data_file_a_page_read_is_watched_through_the_list_that_admits_it() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n  templates \"templates\"\n  include \"data/*.yaml\"\n}\ncontent {\n  collections {\n    _root { template \"page.typ\" }\n  }\n}\nserve { open #false; }",
    );
    t.write("data/authors.yaml", "keeper: One person\n");
    t.write(
        "templates/page.typ",
        "#import \"/.baudelaire/site/html.typ\": h\n#let authors = yaml(\"/data/authors.yaml\")\n#let page(page, body) = h(\"main\", { body; h(\"p\", authors.keeper) })\n",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    let srv = Serve::start(&t, &[]);
    let (_, body) = srv.get("/");
    assert!(body.contains("One person"), "first build: {body}");

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write("data/authors.yaml", &format!("keeper: Soul {n}\n"));
    });
    assert!(pushed, "editing a tracked data file pushed no reload");
    let (_, body) = srv.get("/");
    assert!(body.contains("Soul "), "rebuilt page: {body}");
}

/// Editing a `.md` page reaches the dev server.
#[test]
#[cfg(feature = "markdown")]
fn a_markdown_page_edit_rebuilds_and_reloads() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/posts/hello.md",
        "---\ntitle: Hi\n---\n\nmarkdown v0\n",
    );
    let srv = Serve::start(&t, &[]);
    let (code, body) = srv.get("/posts/hello/");
    assert_eq!(code, 200, "markdown page not published: {body}");
    assert!(body.contains("markdown v0"), "first build: {body}");

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write(
            "content/posts/hello.md",
            &format!("---\ntitle: Hi\n---\n\nmarkdown v{n}\n"),
        );
    });
    assert!(pushed, "editing a `.md` page pushed no reload");
    let (_, body) = srv.get("/posts/hello/");
    assert!(
        !body.contains("markdown v0"),
        "still the first build: {body}"
    );
}

/// A non-`.typ` file a page reads from *inside* `content/` triggers a rebuild.
///
/// `Engine::outside` drops a directory lying inside a watched tree from the
/// tracked set, so narrowing that tree to `.typ` leaves such a file unwatched.
#[test]
fn a_data_file_beside_a_page_is_watched() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write("content/posts/data.json", "{ \"who\": \"first\" }");
    t.write(
        "content/posts/hello.typ",
        "#let frontmatter = (title: \"Hi\",)\n#json(\"data.json\").who",
    );
    let srv = Serve::start(&t, &[]);
    let (code, body) = srv.get("/posts/hello/");
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("first"), "first build: {body}");

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write(
            "content/posts/data.json",
            &format!("{{ \"who\": \"later {n}\" }}"),
        );
    });
    assert!(pushed, "editing a data file beside a page pushed no reload");
    let (_, body) = srv.get("/posts/hello/");
    assert!(body.contains("later "), "rebuilt page: {body}");
}

/// A declared source, the one input that typically sits *outside* every
/// watched tree: `paths { sources }` may name a file above the project root,
/// and nothing else looks there.
///
/// Markdown on purpose, and gated with it: a `.md` source is read by baudelaire
/// rather than opened by typst, so `Filter::sourced` is all that watches it.
#[cfg(feature = "markdown")]
#[test]
fn a_declared_source_outside_the_project_is_watched() {
    let t = Site::new();
    t.write(
        "site/config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n  sources {\n    notes \"../notes.md\"\n  }\n}\nserve { open #false; }",
    );
    // Above the project root, which is what makes this the interesting case.
    t.write("notes.md", "First.\n");
    t.write(
        "site/content/page.md",
        ";;;\ntitle \"Page\"\nsource \"notes\"\n;;;\n",
    );
    let srv = Serve::start(&t, &["--root", "site"]);
    let (code, body) = srv.get("/page/");
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("First."), "first build: {body}");

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write("notes.md", &format!("Later {n}.\n"));
    });
    assert!(pushed, "editing a declared source pushed no reload");
    let (_, body) = srv.get("/page/");
    assert!(body.contains("Later "), "rebuilt page: {body}");
}

/// The same declaration, but the file is not there when the session starts: a
/// path that does not resolve spells differently from the same path once it
/// does, which is the case a lexical fallback loses.
#[cfg(feature = "markdown")]
#[test]
fn a_declared_source_created_after_the_session_starts_is_watched() {
    let t = Site::new();
    t.write(
        "site/config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n  sources {\n    notes \"../notes.md\"\n  }\n}\nserve { open #false; }",
    );
    t.write(
        "site/content/page.md",
        ";;;\ntitle \"Page\"\nsource \"notes\"\n;;;\n",
    );
    let srv = Serve::start(&t, &["--root", "site"]);
    let (code, _) = srv.get("/page/");
    assert_ne!(
        code, 200,
        "the sourced file is missing: the build must fail"
    );

    let pushed = awaits_reload(&srv, || t.write("notes.md", "Arrived.\n"));
    assert!(pushed, "creating a declared source pushed no reload");
    let (code, body) = srv.get("/page/");
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("Arrived."), "rebuilt page: {body}");
}

/// The same hole in `templates/`: a template's own data file.
#[test]
fn a_data_file_a_template_reads_from_its_own_tree_is_watched() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n  templates \"templates\"\n}\ncontent {\n  collections {\n    _root { template \"page.typ\" }\n  }\n}\nserve { open #false; }",
    );
    t.write("templates/authors.yaml", "keeper: One person\n");
    t.write(
        "templates/page.typ",
        "#import \"/.baudelaire/site/html.typ\": h\n#let authors = yaml(\"/templates/authors.yaml\")\n#let page(page, body) = h(\"main\", { body; h(\"p\", authors.keeper) })\n",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    let srv = Serve::start(&t, &[]);
    let (_, body) = srv.get("/");
    assert!(body.contains("One person"), "first build: {body}");

    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write("templates/authors.yaml", &format!("keeper: Soul {n}\n"));
    });
    assert!(pushed, "editing a template's data file pushed no reload");
    let (_, body) = srv.get("/");
    assert!(body.contains("Soul "), "rebuilt page: {body}");
}

#[test]
fn config_edit_reloads_and_pushes_reload() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nhome",
    );
    let srv = Serve::start(&t, &[]);

    // Only the config file is edited, and it sits outside every watch root.
    let mut n = 0;
    let pushed = awaits_reload(&srv, || {
        n += 1;
        t.write(
            "config.kdl",
            &format!(
                "site \"S{n}\"\npaths {{\n  content \"content\"\n  dist \"public\"\n}}\nserve {{ open #false; }}"
            ),
        );
    });
    assert!(pushed, "config edit did not trigger a rebuild + reload");
}

#[test]
fn serve_serves_index_at_root() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"site "S"
        paths {
            content "content"
            dist "public"
        }
        serve { open #false; }"#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"Home\",)\nwelcome home",
    );
    let srv = Serve::start(&t, &["--no-watch"]);
    let (code, body) = srv.get("/");
    assert_eq!(code, 200);
    assert!(body.contains("welcome home"));
}

/// A `config.kdl` reload that moves `paths { dist }` must reach the request
/// thread, which captures the served root.
#[test]
fn a_config_reload_moves_the_served_root() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nfirst dist",
    );
    let srv = Serve::start(&t, &[]);
    assert!(srv.get("/").1.contains("first dist"));

    // An edit made before the watcher is up is seen by nobody, so it is
    // re-issued until it lands.
    let edit = || {
        t.write(
            "content/index.typ",
            "#let frontmatter = (title: \"H\",)\nsecond dist",
        );
        t.write(
            "config.kdl",
            "site \"S\"\npaths {\n  content \"content\"\n  dist \"other\"\n}\nserve { open #false; }",
        );
    };
    edit();

    assert!(
        srv.awaiting("second dist", edit),
        "still serving the old dist after a config reload"
    );
}

/// A build failure is a warning whether it is the first build or a later one.
#[test]
fn a_failing_first_build_keeps_the_server_up() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\n#(",
    );

    let srv = Serve::start(&t, &[]);
    // Nothing built, so the request 404s; the point is that it answers at all.
    assert_eq!(srv.get("/").0, 404);

    let edit = || {
        t.write(
            "content/index.typ",
            "#let frontmatter = (title: \"H\",)\nfixed",
        );
    };
    edit();

    assert!(
        srv.awaiting("fixed", edit),
        "server did not recover once the page was fixed"
    );
}

/// Slugs keep Unicode letters, and a browser percent-encodes every non-ASCII
/// byte, so without decoding the request path every such page 404s in `serve`.
#[test]
fn a_unicode_url_is_served() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/posts/café.typ",
        "#let frontmatter = (title: \"Café\",)\nfound me",
    );
    let srv = Serve::start(&t, &["--no-watch"]);

    let (code, body) = srv.get_raw("/posts/caf%C3%A9/");
    assert_eq!(code, 200, "percent-encoded: {body}");
    assert!(body.contains("found me"), "{body}");
    // Traversal is still refused after decoding.
    assert_eq!(srv.get_raw("/%2e%2e/config.kdl").0, 404);
}

/// Open the live-reload stream, then apply `trigger` until a reload arrives.
fn awaits_reload(srv: &Serve, trigger: impl FnMut()) -> bool {
    awaits_event(srv, "data: reload", trigger)
}

/// Poll the live stream until a line containing `needle` arrives, re-running
/// `trigger` between polls (a watcher may not be armed on the first attempt).
fn awaits_event(srv: &Serve, needle: &str, mut trigger: impl FnMut()) -> bool {
    let needle = needle.to_owned();
    let mut stream = Command::new("curl")
        .args([
            "-s",
            "-N",
            "--max-time",
            "20",
            &format!("http://127.0.0.1:{}/__baudelaire/live", srv.port()),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .expect("curl");

    let reader = BufReader::new(stream.stdout.take().expect("piped stdout"));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in reader.lines().map_while(Result::ok) {
            if line.contains(&needle) {
                let _ = tx.send(());
                return;
            }
        }
    });

    let seen = (0..40).any(|_| {
        trigger();
        rx.recv_timeout(Duration::from_millis(250)).is_ok()
    });
    let _ = stream.kill();
    let _ = stream.wait();
    seen
}

/// A rebuild that fails puts its diagnostic on the stream, so the browser can
/// say so.
#[test]
fn a_failed_rebuild_pushes_its_diagnostic_to_the_stream() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nv1",
    );
    let srv = Serve::start(&t, &[]);

    let mut n = 0;
    let pushed = awaits_event(&srv, "event: failed", || {
        // An unclosed code block, so the rebuild fails.
        n += 1;
        t.write(
            "content/index.typ",
            &format!("#let frontmatter = (title: \"H\",)\n#[ broken {n}"),
        );
    });
    assert!(pushed, "no failure event pushed");
}

/// The source-mapped preview, end to end: `serve --spans` stamps every element
/// with where it was written, and the endpoint the alt-click handler calls
/// hands that location to the configured editor.
#[test]
fn alt_click_opens_the_stamped_location_in_the_editor() {
    let t = Site::new();
    t.write(
        "config.kdl",
        // The "editor" records what it was handed, as separate words: an
        // ordinary command, not a command line the server had to parse.
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n\
         serve {\n  open #false\n  editor \"sh\" \"-c\" \"echo {file}:{line}:{column} > opened.txt\"\n}",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nA paragraph.",
    );
    let srv = Serve::start(&t, &["--spans"]);

    let (code, body) = srv.get("/");
    assert_eq!(code, 200);
    assert!(
        body.contains("data-typst=\"content/index.typ:2:1\""),
        "page carries no source stamp: {body}"
    );

    let (code, body) = srv.get_from_page("/__baudelaire/open?at=content/index.typ:2:1");
    assert_eq!(code, 200, "{body}");
    // The editor runs on its own, so the file it writes appears a moment later.
    let opened = (0..40)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            t.exists("opened.txt").then(|| t.read("opened.txt"))
        })
        .expect("the editor command never ran");
    assert!(
        opened.trim().ends_with("content/index.typ:2:1"),
        "editor got {opened}"
    );
}

/// The location arrives as a request, so it is checked as one: a path that
/// leaves the project is refused, and an unconfigured editor says what to
/// configure rather than failing silently.
#[test]
fn the_open_endpoint_refuses_what_it_cannot_open() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n\
         serve {\n  open #false\n  editor \"sh\" \"-c\" \"echo {file} > opened.txt\"\n}",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nA paragraph.",
    );
    let srv = Serve::start(&t, &["--spans"]);

    let (code, _) = srv.get("/__baudelaire/open?at=content/index.typ:2:1");
    assert_eq!(code, 403, "a request that is not a page was accepted");

    let (code, _) = srv.get_raw_from_page("/__baudelaire/open?at=../../etc/hostname:1:1");
    assert_eq!(code, 404, "a path outside the project was accepted");
    let (code, _) = srv.get_from_page("/__baudelaire/open?at=content/index.typ");
    assert_eq!(code, 400, "a location with no line was accepted");
    assert!(
        !t.exists("opened.txt"),
        "a refused location still ran a command"
    );
}

/// With no `serve { editor }`, the endpoint answers with what to set instead of
/// guessing at a program to launch.
#[test]
fn the_open_endpoint_says_when_no_editor_is_configured() {
    let t = Site::new();
    t.write(
        "config.kdl",
        "site \"S\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\nserve { open #false; }",
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nA paragraph.",
    );
    let srv = Serve::start(&t, &["--spans"]);

    let (code, body) = srv.get_from_page("/__baudelaire/open?at=content/index.typ:2:1");
    assert_eq!(code, 501, "{body}");
    assert!(body.contains("editor"), "unhelpful refusal: {body}");
}

/// `-q` still says where the server is listening.
///
/// `--port 0` asks the OS for a free port, so without the line the address a
/// caller has to connect to appears nowhere.
#[test]
fn a_quiet_server_still_names_the_address_it_bound() {
    let t = Site::new();
    t.write(
        "config.kdl",
        r#"
            site "Quiet"
            paths {
                content "content"
                dist "public"
            }
            serve { open #false; }
        "#,
    );
    t.write(
        "content/index.typ",
        "#let frontmatter = (title: \"H\",)\nbody",
    );

    // Spawned here rather than through `Serve`, which picks its own port and
    // captures no stderr.
    let mut child = Command::new(env!("CARGO_BIN_EXE_baudelaire"))
        .current_dir(&t.root)
        .args(["-q", "serve", "--port", "0", "--no-open", "--no-watch"])
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("serve");

    let reader = BufReader::new(child.stderr.take().expect("piped stderr"));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in reader.lines().map_while(Result::ok) {
            if line.contains("http://127.0.0.1:") {
                let _ = tx.send(line);
                return;
            }
        }
    });
    let line = rx.recv_timeout(Duration::from_secs(10));
    let _ = child.kill();
    let _ = child.wait();
    let line = line.expect("no address line under `-q`");
    // A real port, not the `0` that was asked for.
    let port: u16 = line
        .rsplit_once("127.0.0.1:")
        .and_then(|(_, rest)| rest.split(['/', ' ']).next())
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or_else(|| panic!("no port in `{line}`"));
    assert!(port > 0, "{line}");
}
