//! That Markdown renders a block to a line, styled, and traced to its source.

use std::fmt::Write;

use sift::diff::{Decoration, FileDiff, Source};
use sift::markdown::{Rendered, Rendering};
use sift::syntax::Syntax;

fn rendering(old: &str, new: &str) -> Rendering {
    let diff = FileDiff::compute(Source::new(old), Source::new(new));
    Rendering::new(&diff, &Syntax::default()).expect("fixtures highlight")
}

fn rendered(text: &str) -> String {
    shown(&rendering("", text).new)
}

fn shown(rendered: &Rendered) -> String {
    let foreground = Syntax::default().foreground();
    let source = rendered.source();
    let mut out = String::new();

    for index in 0..source.len() {
        let origin = rendered.origin(index);
        let lines = format!("{}-{}", origin.start + 1, origin.end);
        writeln!(out, "{lines:>5} │ {}", source.line(index))
            .expect("writing to a String cannot fail");
        for highlight in rendered.highlighting().line(index) {
            if highlight.color == foreground.color && highlight.decoration == Decoration::default()
            {
                continue;
            }
            let Decoration { bold, italic, underline, strikethrough } = highlight.decoration;
            let decorations: String = [
                (bold, " bold"),
                (italic, " italic"),
                (underline, " underline"),
                (strikethrough, " strikethrough"),
            ]
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
            .collect();
            let text = &source.line(index)[highlight.span.start..highlight.span.end];
            writeln!(out, "      ╰ {text:?} {}{decorations}", highlight.color)
                .expect("writing to a String cannot fail");
        }
    }
    out
}

#[test]
fn a_paragraph_wrapped_across_source_lines_renders_as_one_line() {
    insta::assert_snapshot!(rendered(
        "The first sentence runs on\nacross a second line\nand a third.\n\nA second paragraph.\n"
    ));
}

#[test]
fn markup_is_dropped_and_what_it_meant_is_kept_as_style() {
    insta::assert_snapshot!(rendered(
        "# Title\n\nSome **bold**, *italic*, ~~gone~~ and `code`, with [a link](https://example.com) and <https://example.com>.\n"
    ));
}

#[test]
fn lists_number_nest_and_check_off() {
    insta::assert_snapshot!(rendered(
        "- one\n- two\n  - nested\n    - deeper\n\n3. third\n4. fourth\n\n- [ ] open\n- [x] done\n"
    ));
}

#[test]
fn a_quote_keeps_its_bar_and_an_alert_names_its_kind() {
    insta::assert_snapshot!(rendered(
        "> Quoted prose\n> over two lines.\n\n> [!WARNING]\n> Careful.\n"
    ));
}

#[test]
fn a_fenced_code_block_is_highlighted_in_its_language_a_line_at_a_time() {
    insta::assert_snapshot!(rendered(
        "Before.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n"
    ));
}

#[test]
fn front_matter_is_highlighted_as_yaml() {
    insta::assert_snapshot!(rendered("---\ntitle: Notes\n---\n\nBody.\n"));
}

#[test]
fn a_table_lines_up_its_columns_and_rules_off_its_header() {
    insta::assert_snapshot!(rendered(
        "| Name | Count |\n|:-----|------:|\n| apples | 3 |\n| figs | 12 |\n"
    ));
}

#[test]
fn a_table_on_both_sides_is_drawn_to_the_wider_of_each_column() {
    let rendering = rendering(
        "| Name | Count |\n|------|-------|\n| figs | 12 |\n| kiwi | 1 |\n",
        "| Name | Count |\n|------|-------|\n| figs | 12 |\n| dragonfruit | 1 |\n",
    );

    insta::assert_snapshot!(format!(
        "old\n{}\nnew\n{}",
        shown(&rendering.old),
        shown(&rendering.new)
    ));
}
