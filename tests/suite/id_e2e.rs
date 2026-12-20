//! `baudelaire id`: stamping a site in place, through the real binary.

use crate::common::Site;

const CONFIG: &str = "site \"T\"\nurl \"https://example.com\"\npaths { templates \"templates\" }\n";
const TEMPLATE: &str = "#let page(page, body) = html.elem(\"main\", {\n  html.elem(\"p\", \"id=\" + if page.id == none { \"none\" } else { page.id })\n  body\n})\n";

fn site() -> Site {
    let site = Site::with(CONFIG);
    site.write("templates/page.typ", TEMPLATE);
    site
}

fn id_of(text: &str) -> String {
    let shape = regex::Regex::new("\"?([234567abcdefghij][234567a-z]{12})\"?").expect("a pattern");
    shape
        .captures(text)
        .unwrap_or_else(|| panic!("no id in {text}"))[1]
        .to_owned()
}

fn run(site: &Site) -> std::process::Output {
    site.run(&["id"])
}

#[test]
fn a_typst_page_is_stamped_and_the_build_reads_the_id_back() {
    let site = site();
    site.write(
        "content/t.typ",
        "#let frontmatter = (\n  title: \"T\",\n  template: \"page.typ\",\n)\nbody\n",
    );
    let out = run(&site);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    site.build();
    let id = id_of(&site.read("content/t.typ"));
    assert!(site.output("t/index.html").contains(&format!("id={id}")));
}

#[cfg(feature = "markdown")]
#[test]
fn every_markdown_dialect_is_stamped_and_the_build_reads_the_id_back() {
    let site = site();
    site.write(
        "content/y.md",
        "---\ntitle: Y\ntemplate: page.typ\n---\n\nbody\n",
    );
    site.write(
        "content/p.md",
        "+++\ntitle = \"P\"\ntemplate = \"page.typ\"\n+++\n\nbody\n",
    );
    site.write(
        "content/k.md",
        ";;;\ntitle \"K\"\ntemplate \"page.typ\"\n;;;\n\nbody\n",
    );
    let out = run(&site);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    site.build();
    let ids: Vec<String> = ["y", "p", "k"]
        .iter()
        .map(|page| id_of(&site.read(&format!("content/{page}.md"))))
        .collect();
    for (page, id) in ["y", "p", "k"].iter().zip(&ids) {
        assert!(
            site.output(&format!("{page}/index.html"))
                .contains(&format!("id={id}")),
            "{page}"
        );
    }
}

#[test]
fn a_stamped_page_is_not_touched_and_a_second_run_stamps_nothing() {
    let site = site();
    let stamped = "#let frontmatter = (\n  id: \"3lbm7wqk2fh6x\",\n  title: \"A\",\n)\nbody  \n";
    site.write("content/a.typ", stamped);
    site.write("content/b.typ", "#let frontmatter = (title: \"B\",)\nb\n");
    assert!(run(&site).status.success());
    assert_eq!(site.read("content/a.typ"), stamped);
    let once = site.read("content/b.typ");
    assert!(once.contains("id: \""), "{once}");
    assert!(run(&site).status.success());
    assert_eq!(site.read("content/b.typ"), once);
    assert_eq!(site.read("content/a.typ"), stamped);
}

#[test]
fn a_computed_frontmatter_is_refused_with_its_line_and_left_alone() {
    let site = site();
    let computed = "#let base = (title: \"A\",)\n#let frontmatter = base + (draft: false,)\nbody\n";
    site.write("content/a.typ", computed);
    site.write("content/b.typ", "#let frontmatter = (title: \"B\",)\nb\n");
    let out = run(&site);
    assert!(!out.status.success());
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        shown.contains("baudelaire::content::unstampable"),
        "{shown}"
    );
    assert!(shown.contains("id: \""), "{shown}");
    assert_eq!(site.read("content/a.typ"), computed);
    assert!(site.read("content/b.typ").contains("id: \""));
}

#[test]
fn a_page_with_no_frontmatter_is_given_one() {
    let site = site();
    site.write("content/a.typ", "just text\n");
    assert!(run(&site).status.success());
    let text = site.read("content/a.typ");
    assert!(text.starts_with("#let frontmatter = (id: \""), "{text}");
    assert!(text.ends_with("just text\n"), "{text}");
    site.build();
}

#[test]
fn a_copied_page_is_refused_naming_the_cure() {
    let site = site();
    let page = "#let frontmatter = (id: \"3lbm7wqk2fh6x\", title: \"A\",)\nbody\n";
    site.write("content/a.typ", page);
    site.write("content/b.typ", page);
    let out = site.run(&["build"]);
    assert!(!out.status.success());
    let shown =
        String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
    assert!(shown.contains("duplicate_uid"), "{shown}");
    assert!(shown.contains("baudelaire id"), "{shown}");
}
