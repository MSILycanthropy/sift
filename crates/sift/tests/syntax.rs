//! That highlighting lands on the right bytes with the right colours.

use std::fmt::Write;
use std::path::Path;

use sift::diff::{Decoration, Source};
use sift::syntax::Syntax;

fn painted(text: &str, path: &str) -> Vec<(String, String)> {
    let source = Source::new(text);
    let highlighting = Syntax::default().highlight(&source, Path::new(path)).expect("valid source");

    (0..source.len())
        .flat_map(|index| {
            let line = source.line(index);
            highlighting
                .line(index)
                .iter()
                .map(|highlight| {
                    (
                        line[highlight.span.start..highlight.span.end].to_owned(),
                        highlight.color.to_string(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn decorated(text: &str, path: &str) -> String {
    let source = Source::new(text);
    let highlighting = Syntax::default().highlight(&source, Path::new(path)).expect("valid source");
    let mut out = String::new();

    for index in 0..source.len() {
        let line = source.line(index);
        for highlight in highlighting.line(index) {
            if highlight.decoration == Decoration::default() {
                continue;
            }
            let Decoration { bold, italic, underline, strikethrough } = highlight.decoration;
            let names = [
                (bold, "bold"),
                (italic, "italic"),
                (underline, "underline"),
                (strikethrough, "strikethrough"),
            ]
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
            .collect::<Vec<_>>()
            .join(" ");
            writeln!(out, "{:?} {names}", &line[highlight.span.start..highlight.span.end])
                .expect("writing to a String cannot fail");
        }
    }
    out
}

fn color_of(painted: &[(String, String)], token: &str) -> String {
    painted
        .iter()
        .find(|(text, _)| text == token)
        .map_or_else(|| panic!("no span for {token:?}"), |(_, color)| color.clone())
}

#[test]
fn rust_keywords_strings_and_comments_take_their_theme_colours() {
    let painted = painted("let name = \"sift\"; // hi\n", "demo.rs");

    assert_eq!(color_of(&painted, "let"), "#9d7cd8");
    assert_eq!(color_of(&painted, "\"sift\""), "#9ece6a");
    assert_eq!(color_of(&painted, "// hi"), "#565f89");
    assert_eq!(color_of(&painted, ";"), "#89ddff");
}

#[test]
fn a_comment_marker_is_painted_with_the_comment_it_opens() {
    let painted = painted("let name = \"sift\"; // hi\n", "demo.rs");

    assert!(painted.iter().any(|(text, _)| text == "// hi"));
}

#[test]
fn spans_of_a_line_are_contiguous_and_cover_it_exactly() {
    let text = "fn main() {\n    println!(\"{}\", 42);\n}\n";
    let source = Source::new(text);
    let highlighting =
        Syntax::default().highlight(&source, Path::new("demo.rs")).expect("valid source");

    for index in 0..source.len() {
        let mut at = 0;
        for highlight in highlighting.line(index) {
            assert_eq!(highlight.span.start, at);
            at = highlight.span.end;
        }
        assert_eq!(at, source.line(index).len());
    }
}

#[test]
fn an_unknown_extension_falls_back_to_plain_text_without_failing() {
    let painted = painted("let name = \"sift\";\n", "demo.unheardof");

    assert_eq!(painted.len(), 1);
    assert_eq!(painted[0].1, "#c0caf5");
}

#[test]
fn a_file_is_highlighted_by_the_grammar_its_extension_names() {
    let painted = painted("[package]\nname = \"sift\"\n", "Cargo.toml");

    assert_eq!(color_of(&painted, "package"), "#73daca");
    assert_eq!(color_of(&painted, "\"sift\""), "#9ece6a");
}

#[test]
fn a_file_without_an_extension_is_highlighted_by_its_shebang() {
    let painted = painted("#!/usr/bin/env bash\necho hi\n", "script");

    assert_eq!(color_of(&painted, "#!/usr/bin/env bash"), "#7dcfff");
    assert_eq!(color_of(&painted, "echo"), "#2ac3de");
}

#[test]
fn a_yml_file_is_highlighted_as_yaml() {
    let painted = painted("name: sift\n", "config.yml");

    assert_ne!(color_of(&painted, "name"), "#c0caf5");
}

#[test]
fn a_tf_file_is_highlighted_as_terraform() {
    let painted = painted("variable \"name\" {\n  type = string\n}\n", "main.tf");

    assert_ne!(color_of(&painted, "variable"), "#c0caf5");
    assert_ne!(color_of(&painted, "string"), "#c0caf5");
}

#[test]
fn a_tfvars_file_is_highlighted_as_terraform() {
    let painted = painted("replicas = 3\n", "production.tfvars");

    assert_ne!(color_of(&painted, "3"), "#c0caf5");
}

#[test]
fn an_erb_template_paints_its_ruby_and_its_html() {
    let painted = painted("<p><%= user.name if admin? %></p>\n", "show.html.erb");

    assert_eq!(color_of(&painted, "<%="), "#9d7cd8");
    assert_ne!(color_of(&painted, "if"), "#c0caf5");
    assert_ne!(color_of(&painted, "p"), "#c0caf5");
}

#[test]
fn a_gemfile_is_highlighted_as_ruby() {
    let painted = painted("gem \"rails\"\n", "Gemfile");

    assert_eq!(color_of(&painted, "\"rails\""), "#9ece6a");
}

#[test]
fn a_justfile_is_highlighted_by_its_file_name() {
    let painted = painted("build:\n    cargo build\n", "justfile");

    assert_ne!(color_of(&painted, "build"), "#c0caf5");
}

#[test]
fn a_comment_takes_the_italics_its_theme_gives_it() {
    insta::assert_snapshot!(decorated("let name = \"sift\"; // hi\n", "demo.rs"));
}

#[test]
fn markdown_is_bold_italic_and_struck_through_where_its_theme_says() {
    insta::assert_snapshot!(decorated(
        "# Title\n\nSome **bold**, *italic* and ~~gone~~ text, with [a link](https://example.com).\n",
        "notes.md"
    ));
}

fn locale(groups: usize) -> Source {
    let mut text = String::from("en:\n");
    for group in 0..groups {
        writeln!(text, "  group_{group}:").expect("a string takes writes");
        for key in 0..8 {
            writeln!(text, "    key_{key}: \"Message {key} of group {group}\"")
                .expect("a string takes writes");
        }
    }

    Source::new(text)
}

#[test]
fn a_large_file_is_highlighted_only_on_the_lines_asked_for() {
    let source = locale(400);
    let highlighting = Syntax::default()
        .highlight_lines(&source, Path::new("en.yml"), std::slice::from_ref(&(1804..1808)))
        .expect("valid source");

    for line in 0..source.len() {
        assert_eq!(highlighting.line(line).is_empty(), !(1804..1808).contains(&line));
    }
}

#[test]
fn lines_asked_for_out_of_a_large_file_are_coloured_as_the_whole_file_colours_them() {
    let source = locale(400);
    let syntax = Syntax::default();
    let whole = syntax.highlight(&source, Path::new("en.yml")).expect("valid source");
    let asked = syntax
        .highlight_lines(&source, Path::new("en.yml"), &[7..12, 1804..1808])
        .expect("valid source");

    for line in (7..12).chain(1804..1808) {
        assert_eq!(asked.line(line), whole.line(line));
    }
}

#[test]
fn a_large_file_asked_for_most_of_its_lines_is_highlighted_whole() {
    let source = locale(400);
    let highlighting = Syntax::default()
        .highlight_lines(&source, Path::new("en.yml"), std::slice::from_ref(&(0..3000)))
        .expect("valid source");

    assert_ne!(highlighting.line(3500), []);
}

#[test]
fn a_small_file_is_highlighted_whole_whichever_lines_are_asked_for() {
    let source = locale(4);
    let highlighting = Syntax::default()
        .highlight_lines(&source, Path::new("en.yml"), std::slice::from_ref(&(2..3)))
        .expect("valid source");

    assert_ne!(highlighting.line(30), []);
}
