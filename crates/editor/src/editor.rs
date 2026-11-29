//! The text itself: what keys do to it, and how it is drawn.

use std::hash::{Hash, Hasher};

use keys::Key;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Widget;
use tui_textarea::{Input, TextArea, WrapMode};

use crate::{Mark, Styles};

/// Text being typed, with a cursor in it. One line that scrolls sideways, or
/// many lines wrapped at words. Marks last until the text next changes.
#[derive(Clone, Debug)]
pub struct Editor {
    area: TextArea<'static>,
    marks: Vec<Mark>,
    base: Style,
    single: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(Styles::default())
    }
}

impl PartialEq for Editor {
    fn eq(&self, other: &Self) -> bool {
        self.single == other.single
            && self.area.lines() == other.area.lines()
            && self.area.cursor() == other.area.cursor()
            && self.area.selection_range() == other.area.selection_range()
            && self.marks == other.marks
            && self.base == other.base
    }
}

impl Eq for Editor {}

impl Hash for Editor {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.single.hash(state);
        self.area.lines().hash(state);
        self.area.cursor().hash(state);
        self.area.selection_range().hash(state);
        self.marks.hash(state);
        self.base.hash(state);
    }
}

impl Editor {
    pub fn new(styles: Styles) -> Self {
        let mut area = TextArea::default();
        area.set_wrap_mode(WrapMode::WordOrGlyph);

        Self::styled(area, styles, false)
    }

    pub fn line(styles: Styles) -> Self {
        Self::styled(TextArea::default(), styles, true)
    }

    fn styled(mut area: TextArea<'static>, styles: Styles, single: bool) -> Self {
        area.set_style(styles.base);
        area.set_cursor_line_style(styles.base);
        area.set_cursor_style(styles.cursor);
        area.set_selection_style(styles.selection);

        Self { area, marks: Vec::new(), base: styles.base, single }
    }

    pub fn text(&self) -> String {
        self.area.lines().join("\n")
    }

    pub fn lines(&self) -> &[String] {
        self.area.lines()
    }

    pub fn is_empty(&self) -> bool {
        self.area.is_empty()
    }

    pub fn set(&mut self, text: &str) {
        let lines: Vec<String> = self.kept(text).split('\n').map(str::to_owned).collect();
        let last = lines.len() - 1;
        let end = lines[last].chars().count();
        self.area.set_lines(lines, (last, end));
        self.marks.clear();
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    pub fn insert(&mut self, text: &str) -> bool {
        let kept = self.kept(text);
        let changed = !kept.is_empty() && self.area.insert_str(kept);
        self.changed(changed)
    }

    pub fn key(&mut self, key: Key) -> bool {
        let Some(input) = input(key) else {
            return false;
        };
        let breaks = matches!(input.key, tui_textarea::Key::Enter)
            || matches!(input, Input { key: tui_textarea::Key::Char('m'), ctrl: true, .. });
        if self.single && breaks {
            return false;
        }
        let changed = self.area.input(input);

        self.changed(changed)
    }

    pub fn mark(&mut self, marks: Vec<Mark>) {
        self.area.clear_custom_highlight();
        let lines = self.area.lines();
        let fits = |mark: &Mark| {
            let within = |place: crate::Place| {
                lines.get(place.line).is_some_and(|line| line.is_char_boundary(place.byte))
            };
            mark.start < mark.end && within(mark.start) && within(mark.end)
        };
        let marks: Vec<Mark> = marks.into_iter().filter(fits).collect();
        for mark in &marks {
            let range = ((mark.start.line, mark.start.byte), (mark.end.line, mark.end.byte));
            self.area.custom_highlight(range, self.base.patch(mark.style), mark.layer);
        }
        self.marks = marks;
    }

    pub fn rows(&mut self, width: u16) -> u16 {
        self.area.measure(width).content_rows
    }

    fn kept(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.single { text.replace('\n', " ") } else { text }
    }

    fn changed(&mut self, changed: bool) -> bool {
        if changed {
            self.area.clear_custom_highlight();
            self.marks.clear();
        }

        changed
    }
}

impl Widget for &Editor {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        (&self.area).render(area, buffer);
    }
}

fn input(key: Key) -> Option<Input> {
    let modifiers = key.modifiers();
    let key = match key.code() {
        KeyCode::Char(character) => tui_textarea::Key::Char(character),
        KeyCode::F(number) => tui_textarea::Key::F(number),
        KeyCode::Backspace => tui_textarea::Key::Backspace,
        KeyCode::Enter => tui_textarea::Key::Enter,
        KeyCode::Left => tui_textarea::Key::Left,
        KeyCode::Right => tui_textarea::Key::Right,
        KeyCode::Up => tui_textarea::Key::Up,
        KeyCode::Down => tui_textarea::Key::Down,
        KeyCode::Tab => tui_textarea::Key::Tab,
        KeyCode::Delete => tui_textarea::Key::Delete,
        KeyCode::Home => tui_textarea::Key::Home,
        KeyCode::End => tui_textarea::Key::End,
        KeyCode::PageUp => tui_textarea::Key::PageUp,
        KeyCode::PageDown => tui_textarea::Key::PageDown,
        KeyCode::Esc => tui_textarea::Key::Esc,
        _ => return None,
    };

    Some(Input {
        key,
        ctrl: modifiers.contains(KeyModifiers::CONTROL),
        alt: modifiers.contains(KeyModifiers::ALT),
        shift: modifiers.contains(KeyModifiers::SHIFT),
    })
}
