use std::path::Path;

use super::Stamp;
use crate::content::{Data, Uid};
use crate::error::Refusal;

fn uid() -> Uid {
    "3lbm7wqk2fh6x".parse().expect("an id")
}

fn stamped(path: &str, text: &str, data: &Data) -> String {
    let edit = Stamp::new(Path::new(path), text, data, uid())
        .edit()
        .expect("stampable");
    edit.apply(text)
}

fn refused(path: &str, text: &str, data: &Data) -> Option<Refusal> {
    match Stamp::new(Path::new(path), text, data, uid()).edit() {
        Err(crate::error::BaudelaireErrorKind::Content(error)) => error.refusal(),
        _ => None,
    }
}

#[test]
fn a_multiline_dict_gets_the_id_first_at_its_own_indentation() {
    let text = "#let frontmatter = (\n    title: \"A\",\n    draft: true,\n)\n\nBody.\n";
    assert_eq!(
        stamped("a.typ", text, &Data::Export),
        "#let frontmatter = (\n    id: \"3lbm7wqk2fh6x\",\n    title: \"A\",\n    draft: true,\n)\n\nBody.\n"
    );
}

#[test]
fn a_comment_on_the_opening_line_stays_with_it() {
    let text = "#let frontmatter = ( // meta\n  title: \"A\",\n)\n";
    assert_eq!(
        stamped("a.typ", text, &Data::Export),
        "#let frontmatter = ( // meta\n  id: \"3lbm7wqk2fh6x\",\n  title: \"A\",\n)\n"
    );
}

#[test]
fn a_one_line_dict_gets_the_id_inline() {
    let text = "#let frontmatter = (title: \"A\", slug: \"b\",)\nBody.\n";
    assert_eq!(
        stamped("a.typ", text, &Data::Export),
        "#let frontmatter = (id: \"3lbm7wqk2fh6x\", title: \"A\", slug: \"b\",)\nBody.\n"
    );
}

#[test]
fn an_empty_dict_becomes_one_holding_the_id() {
    assert_eq!(
        stamped("a.typ", "#let frontmatter = (:)\nBody.\n", &Data::Export),
        "#let frontmatter = (id: \"3lbm7wqk2fh6x\",)\nBody.\n"
    );
}

#[test]
fn a_crlf_page_keeps_its_line_endings() {
    let text = "#let frontmatter = (\r\n  title: \"A\",\r\n)\r\n";
    assert_eq!(
        stamped("a.typ", text, &Data::Export),
        "#let frontmatter = (\r\n  id: \"3lbm7wqk2fh6x\",\r\n  title: \"A\",\r\n)\r\n"
    );
}

#[test]
fn a_page_with_no_frontmatter_gets_one() {
    assert_eq!(
        stamped("a.typ", "Body.\n", &Data::Empty),
        "#let frontmatter = (id: \"3lbm7wqk2fh6x\",)\n\nBody.\n"
    );
}

#[test]
fn a_frontmatter_that_is_not_a_literal_is_refused() {
    for text in [
        "#let frontmatter = base + (title: \"A\",)\n",
        "#let frontmatter = build()\n",
        "#let frontmatter = meta\n",
    ] {
        assert_eq!(
            refused("a.typ", text, &Data::Export),
            Some(Refusal::Computed),
            "{text}"
        );
    }
}

#[test]
fn an_imported_frontmatter_is_refused() {
    assert_eq!(
        refused(
            "a.typ",
            "#import \"meta.typ\": frontmatter\nBody.\n",
            &Data::Export
        ),
        Some(Refusal::Computed)
    );
}

#[test]
fn a_new_frontmatter_goes_after_a_byte_order_mark() {
    assert_eq!(
        stamped("a.typ", "\u{feff}Body.\n", &Data::Empty),
        "\u{feff}#let frontmatter = (id: \"3lbm7wqk2fh6x\",)\n\nBody.\n"
    );
}

#[test]
fn a_comment_holding_the_line_break_after_the_paren_is_refused_not_written_into() {
    let text = "#let frontmatter = ( /* meta\n spans */\n  title: \"A\",\n)\n";
    assert_eq!(refused("a.typ", text, &Data::Export), Some(Refusal::Unheld));
}

#[cfg(feature = "markdown")]
mod markdown {
    use super::*;

    #[test]
    fn each_dialect_gets_its_own_first_line() {
        let data = Data::Empty;
        assert_eq!(
            stamped("a.md", "---\ntitle: A\n---\n\nBody.\n", &data),
            "---\nid: \"3lbm7wqk2fh6x\"\ntitle: A\n---\n\nBody.\n"
        );
        assert_eq!(
            stamped("a.md", "+++\ntitle = \"A\"\n+++\n\nBody.\n", &data),
            "+++\nid = \"3lbm7wqk2fh6x\"\ntitle = \"A\"\n+++\n\nBody.\n"
        );
        assert_eq!(
            stamped("a.md", ";;;\ntitle \"A\"\n;;;\n\nBody.\n", &data),
            ";;;\nid \"3lbm7wqk2fh6x\"\ntitle \"A\"\n;;;\n\nBody.\n"
        );
    }

    #[test]
    fn an_empty_block_and_a_crlf_page_are_stamped_in_place() {
        let data = Data::Empty;
        assert_eq!(
            stamped("a.md", "---\n---\nBody.\n", &data),
            "---\nid: \"3lbm7wqk2fh6x\"\n---\nBody.\n"
        );
        assert_eq!(
            stamped("a.md", "---\r\ntitle: A\r\n---\r\nBody.\r\n", &data),
            "---\r\nid: \"3lbm7wqk2fh6x\"\r\ntitle: A\r\n---\r\nBody.\r\n"
        );
    }

    #[test]
    fn a_page_with_no_block_gets_a_yaml_one() {
        assert_eq!(
            stamped("a.md", "Body.\n", &Data::Empty),
            "---\nid: \"3lbm7wqk2fh6x\"\n---\n\nBody.\n"
        );
    }

    #[test]
    fn a_block_that_cannot_take_a_first_line_is_refused_with_its_parser_s_reason() {
        let text = "---\n{title: A}\n---\nBody.\n";
        assert_eq!(refused("a.md", text, &Data::Empty), Some(Refusal::Unparsed));
        let Err(crate::error::BaudelaireErrorKind::Content(error)) =
            Stamp::new(Path::new("a.md"), text, &Data::Empty, uid()).edit()
        else {
            panic!("refused");
        };
        assert!(std::error::Error::source(&*error).is_some());
    }

    #[test]
    fn a_new_block_goes_after_a_byte_order_mark() {
        assert_eq!(
            stamped("a.md", "\u{feff}Body.\n", &Data::Empty),
            "\u{feff}---\nid: \"3lbm7wqk2fh6x\"\n---\n\nBody.\n"
        );
    }
}
