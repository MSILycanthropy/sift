//! That a few lines of a diff are drawn as the viewer draws them, numbered from where they start.

use std::path::Path;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use sift::diff::Source;
use sift::theme::Theme;
use sift::ui::{Draw, Excerpt, Indicators, Mode, Presentation};

const HUNK: &str = "\
@@ -38,4 +38,5 @@ fn theme(name: &str) {
 fn theme(name: &str) {
-    let theme = themes::get(name).unwrap();
+    let theme = themes::get(name).unwrap_or(DEFAULT);
+    log(theme);
 }
\\ No newline at end of file";

fn unified() -> Presentation {
    Presentation { mode: Mode::Unified, indicators: Indicators::Signs, ..Presentation::default() }
}

fn hunk(presentation: Presentation) -> Excerpt {
    Excerpt::of_hunk(HUNK, Path::new("src/theme.rs"), presentation, &Theme::default())
        .expect("the hunk reads")
}

fn drawn(excerpt: &Excerpt, width: u16) -> (String, Buffer) {
    let area = Rect::new(0, 0, width, excerpt.height(width));
    let mut buffer = Buffer::empty(area);
    excerpt.render(area, &mut buffer);
    let rows: Vec<String> = (0..area.height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect();

    (rows.join("\n"), buffer)
}

#[test]
fn a_hunk_is_drawn_in_one_column_numbered_from_where_it_starts() {
    insta::assert_snapshot!(drawn(&hunk(unified()), 64).0);
}

#[test]
fn a_hunk_is_drawn_side_by_side_when_the_diff_is() {
    let split = Presentation { mode: Mode::SideBySide, ..unified() };

    insta::assert_snapshot!(drawn(&hunk(split), 100).0);
}

#[test]
fn only_the_last_rows_asked_for_are_kept_with_their_own_numbers() {
    let (text, _) = drawn(&hunk(unified()).last(2), 64);

    assert_eq!(text.lines().count(), 2);
    assert!(text.lines().next().is_some_and(|row| row.contains("40 +    log(theme);")));
    assert!(text.lines().nth(1).is_some_and(|row| row.contains("40 41")));
}

#[test]
fn the_characters_that_changed_within_a_line_are_tinted_more_strongly() {
    let (text, buffer) = drawn(&hunk(unified()), 64);
    let y = text.lines().position(|row| row.contains("unwrap_or")).expect("the added line");
    let row = text.lines().nth(y).expect("a row");
    let column = |words: &str| {
        let before = row.find(words).map(|at| row[..at].chars().count()).expect("the words");
        u16::try_from(before).expect("a column on screen")
    };
    let y = u16::try_from(y).expect("a row on screen");

    assert_ne!(buffer[(column("_or(DEFAULT)"), y)].bg, buffer[(column("let theme"), y)].bg);
}

#[test]
fn a_long_line_wraps_onto_more_rows_when_the_diff_wraps() {
    let wrapping = Presentation { wrap: true, ..unified() };

    assert_eq!(hunk(unified()).height(40), 5);
    assert!(hunk(wrapping).height(40) > 5);
}

#[test]
fn two_texts_are_drawn_from_line_one_unless_told_where_they_start() {
    let new = |start: Option<usize>| {
        let excerpt = Excerpt::new(
            Source::new("one\n"),
            Source::new("one\ntwo\n"),
            Path::new("notes.txt"),
            unified(),
            &Theme::default(),
        )
        .expect("the texts read");
        let excerpt = match start {
            Some(start) => excerpt.starting(start, start),
            None => excerpt,
        };
        drawn(&excerpt, 30).0
    };

    assert!(new(None).contains("2 +two"));
    assert!(new(Some(99)).contains("100 +two"));
}
