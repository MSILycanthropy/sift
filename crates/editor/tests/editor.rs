//! That typed text lands where the cursor is, wraps at words, and wears the marks laid over it.

use editor::{Editor, Mark, Place, Styles};
use keys::Key;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

fn key(written: &str) -> Key {
    written.parse().unwrap_or_else(|error| panic!("{written} should read: {error}"))
}

fn typed(editor: &mut Editor, text: &str) {
    for character in text.chars() {
        let written = if character == ' ' { "Space".to_owned() } else { character.to_string() };
        editor.key(key(&written));
    }
}

fn drawn(editor: &Editor, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    editor.render(area, &mut buffer);

    buffer
}

fn rows(editor: &Editor, width: u16, height: u16) -> Vec<String> {
    let buffer = drawn(editor, width, height);

    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol().to_owned()).collect();
            row.trim_end().to_owned()
        })
        .collect()
}

fn red(editor: &Editor, width: u16) -> String {
    let buffer = drawn(editor, width, 1);

    (0..width).map(|x| if buffer[(x, 0)].fg == Color::Red { '^' } else { '.' }).collect()
}

fn mark(start: usize, end: usize) -> Mark {
    Mark {
        start: Place { line: 0, byte: start },
        end: Place { line: 0, byte: end },
        style: Style::new().fg(Color::Red),
        layer: 0,
    }
}

#[test]
fn a_typed_character_lands_where_the_cursor_is() {
    let mut editor = Editor::line(Styles::default());
    typed(&mut editor, "helo");
    editor.key(key("←"));
    typed(&mut editor, "l");

    assert_eq!(editor.text(), "hello");
}

#[test]
fn a_key_says_whether_it_changed_the_text() {
    let mut editor = Editor::line(Styles::default());

    assert!(editor.key(key("a")));
    assert!(!editor.key(key("←")));
    assert!(!editor.key(key("Backspace")));
    assert!(!editor.key(key("Esc")));
    assert!(editor.key(key("Delete")));
}

#[test]
fn one_line_never_takes_a_line_break() {
    let mut editor = Editor::line(Styles::default());
    typed(&mut editor, "a");
    editor.key(key("Enter"));
    editor.key(key("S-Enter"));
    editor.key(key("C-m"));
    editor.insert("b\r\nc\nd");

    assert_eq!(editor.lines(), ["ab c d"]);
}

#[test]
fn many_lines_break_on_enter_whether_or_not_shift_is_held() {
    let mut editor = Editor::default();
    typed(&mut editor, "a");
    editor.key(key("Enter"));
    typed(&mut editor, "b");
    editor.key(key("S-Enter"));
    typed(&mut editor, "c");

    assert_eq!(editor.text(), "a\nb\nc");
}

#[test]
fn a_long_line_wraps_between_words_and_says_how_many_rows_it_takes() {
    let mut editor = Editor::default();
    editor.set("review the wrapping here");

    assert_eq!(rows(&editor, 12, 3), ["review the", "wrapping", "here"]);
    assert_eq!(editor.rows(12), 3);
}

#[test]
fn text_that_is_set_leaves_the_cursor_after_it() {
    let mut editor = Editor::default();
    editor.set("one\ntwo");
    typed(&mut editor, "!");

    assert_eq!(editor.text(), "one\ntwo!");
}

#[test]
fn a_mark_styles_its_stretch_counted_in_bytes() {
    let mut editor = Editor::line(Styles::default());
    editor.set("é **b** c");
    editor.mark(vec![mark(3, 8)]);

    assert_eq!(red(&editor, 10), "..^^^^^...");
}

#[test]
fn a_mark_inside_another_shows_over_it() {
    let mut editor = Editor::line(Styles::default());
    editor.set("abcdef");
    let inner = Mark { style: Style::new().fg(Color::Blue), layer: 1, ..mark(2, 4) };
    editor.mark(vec![mark(0, 6), inner]);

    assert_eq!(red(&editor, 7), "^^..^^.");
}

#[test]
fn a_mark_lasts_until_the_text_changes() {
    let mut editor = Editor::line(Styles::default());
    editor.set("abc");
    editor.mark(vec![mark(0, 2)]);
    editor.key(key("←"));
    let moved = red(&editor, 4);
    typed(&mut editor, "x");

    assert_eq!(moved, "^^..");
    assert_eq!(red(&editor, 4), "....");
}

#[test]
fn a_mark_that_falls_outside_the_text_is_dropped() {
    let mut editor = Editor::line(Styles::default());
    editor.set("é");
    let beyond = Mark { end: Place { line: 3, byte: 0 }, ..mark(0, 0) };
    editor.mark(vec![mark(0, 9), mark(1, 2), mark(2, 2), beyond]);

    assert_eq!(red(&editor, 2), "..");
}

#[test]
fn a_mark_keeps_what_it_does_not_set_from_the_text_under_it() {
    let base = Style::new().fg(Color::Green).bg(Color::Black);
    let mut editor = Editor::line(Styles { base, ..Styles::default() });
    editor.set("ab");
    editor.mark(vec![Mark { style: Style::new().bg(Color::Blue), ..mark(0, 1) }]);
    let buffer = drawn(&editor, 3, 1);

    assert_eq!((buffer[(0, 0)].fg, buffer[(0, 0)].bg), (Color::Green, Color::Blue));
    assert_eq!((buffer[(1, 0)].fg, buffer[(1, 0)].bg), (Color::Green, Color::Black));
}
