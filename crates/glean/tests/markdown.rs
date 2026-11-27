//! That Markdown as GitHub writes it is drawn as lines a terminal can show.

use glean::ui::{Colors, Markdown};
use ratatui::style::{Color, Modifier};
use ratatui::text::Line;
use sift::syntax::Syntax;

fn lines(text: &str, width: usize) -> Vec<Line<'static>> {
    let syntax = Syntax::default();

    Markdown { colors: Colors::default(), syntax: &syntax }.lines(text, width)
}

fn drawn(text: &str, width: usize) -> String {
    lines(text, width)
        .iter()
        .map(|line| {
            let row: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const WRITTEN: &str = "\
## Summary

Moves highlighting off **inkjet** and onto *lumis*, see #41 and thanks @alice. \
The old `syntax-theme` files are ~~kept~~ gone: https://example.com/why

- Resolve the palette once
- Follow the pattern:
  1. first
  2. second
- [x] tests pass
- [ ] docs written

> A quote that runs on for long enough that it has to wrap onto a second line.

> [!WARNING]
> SQL is dropped.

```rust
fn main() {
    let total = 42;
}
```

| Theme | Kind |
|---|---|
| tokyonight | dark |
| github | light |

<!-- a comment nobody should see -->
<details><summary>More</summary>
Hidden until opened.
</details>

---

Done :tada:
";

#[test]
fn everything_github_writes_is_drawn() {
    insta::assert_snapshot!(drawn(WRITTEN, 60));
}

#[test]
fn text_wraps_at_words_and_no_line_is_wider_than_its_room() {
    for width in [12, 20, 37, 60] {
        for line in lines(WRITTEN, width) {
            assert!(line.width() <= width, "{width}: {line}");
        }
    }
}

#[test]
fn a_word_too_long_for_a_line_breaks_at_its_edge() {
    assert_eq!(drawn("abcdefghijkl", 5), "abcde\nfghij\nkl");
}

#[test]
fn strong_text_is_bold_and_emphasis_is_italic() {
    let line = lines("**bold** and *soft*", 40).remove(0);
    let styled = |text: &str| {
        line.spans.iter().find(|span| span.content == text).map(|span| span.style.add_modifier)
    };

    assert_eq!(styled("bold"), Some(Modifier::BOLD));
    assert_eq!(styled("soft"), Some(Modifier::ITALIC));
}

#[test]
fn mentions_and_references_are_picked_out_in_the_accent() {
    let accent = Some(Color::from(Colors::default().accent));
    let line = lines("thanks @alice for #41, not a#b or @", 60).remove(0);
    let colored =
        |text: &str| line.spans.iter().find(|span| span.content == text).map(|span| span.style.fg);

    assert_eq!(colored("@alice"), Some(accent));
    assert_eq!(colored("#41"), Some(accent));
    assert!(line.spans.iter().all(|span| span.content != "@" || span.style.fg != accent));
}

#[test]
fn code_in_a_fence_is_highlighted_in_more_than_one_colour() {
    let code = lines("```rust\nfn main() { let total = 42; }\n```", 60).remove(0);
    let mut colours: Vec<Option<Color>> = code.spans.iter().map(|span| span.style.fg).collect();
    colours.sort_by_key(|colour| format!("{colour:?}"));
    colours.dedup();

    assert!(colours.len() > 2, "{colours:?}");
}

#[test]
fn a_fence_is_a_block_as_wide_as_its_room() {
    let filler = Some(Color::from(Colors::default().tints.filler));
    for line in lines("```\nshort\na much longer line of code than the room allows for\n```", 20) {
        assert_eq!(line.width(), 20);
        assert!(line.spans.iter().all(|span| span.style.bg == filler));
    }
}

#[test]
fn nothing_written_draws_nothing() {
    assert_eq!(lines("", 40), Vec::<Line>::new());
    assert_eq!(lines("  \n\n", 40), Vec::<Line>::new());
    assert_eq!(lines("text", 0), Vec::<Line>::new());
}

#[test]
fn a_comment_in_html_is_never_shown() {
    assert_eq!(drawn("before\n\n<!-- hidden -->\n\nafter", 40), "before\n\nafter");
}

#[test]
fn an_image_is_named_by_what_it_shows() {
    assert_eq!(drawn("![a screenshot](https://example.com/a.png)", 60), "[image: a screenshot]");
    assert_eq!(drawn("<img src=\"a.png\" alt=\"the list\">", 60), "[image: the list]");
}
