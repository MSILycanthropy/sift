//! A row of tabs along a terminal screen: the chosen one a pill, the rest
//! plain, each with what it holds, and a way to ask which tab a click landed on.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::Widget;

const CAP_LEFT: &str = "\u{e0b6}";
const CAP_RIGHT: &str = "\u{e0b4}";
const PADDING: u16 = 2;

/// The styles a row of tabs is drawn in, so it takes the colours of the
/// program that shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Styles {
    pub chosen: Style,
    pub cap: Style,
    pub idle: Style,
    pub count: Style,
}

/// One tab: a glyph before its name, its name, and how much it holds. An
/// inert tab is drawn and cannot be chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tab {
    pub icon: &'static str,
    pub label: String,
    pub count: String,
    pub inert: bool,
}

impl Tab {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), ..Self::default() }
    }

    #[must_use]
    pub fn icon(self, icon: &'static str) -> Self {
        Self { icon, ..self }
    }

    #[must_use]
    pub fn count(self, count: impl Into<String>) -> Self {
        Self { count: count.into(), ..self }
    }

    #[must_use]
    pub fn inert(self) -> Self {
        Self { inert: true, ..self }
    }

    fn words(&self) -> u16 {
        let wide = |text: &str| u16::try_from(Span::raw(text).width()).unwrap_or(u16::MAX);
        let icon = if self.icon.is_empty() { 0 } else { wide(self.icon) + 1 };
        let count = if self.count.is_empty() { 0 } else { wide(&self.count) + 1 };

        icon + wide(&self.label) + count
    }

    fn width(&self) -> u16 {
        self.words() + 2 * PADDING
    }
}

/// A row of tabs, one of them chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tabs {
    pub tabs: Vec<Tab>,
    pub chosen: usize,
    pub styles: Styles,
}

impl Tabs {
    pub fn width(&self) -> u16 {
        self.tabs.iter().map(Tab::width).sum()
    }

    pub fn at(&self, area: Rect, column: u16, row: u16) -> Option<usize> {
        if row != area.y {
            return None;
        }
        let mut x = area.x;
        for (index, tab) in self.tabs.iter().enumerate() {
            let end = x.saturating_add(tab.width()).min(area.right());
            if (x..end).contains(&column) {
                return (!tab.inert).then_some(index);
            }
            x = end;
        }

        None
    }
}

impl Widget for &Tabs {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let mut x = area.x;
        let mut write = |text: &str, style: Style, buffer: &mut Buffer| {
            let room = usize::from(area.right().saturating_sub(x));
            (x, _) = buffer.set_stringn(x, area.y, text, room, style);
        };
        for (index, tab) in self.tabs.iter().enumerate() {
            let chosen = index == self.chosen;
            let (body, count) = if chosen {
                (self.styles.chosen, self.styles.chosen.remove_modifier(Modifier::BOLD))
            } else {
                (self.styles.idle, self.styles.count)
            };
            if chosen {
                write(CAP_LEFT, self.styles.cap, buffer);
                write(" ", body, buffer);
            } else {
                write("  ", Style::new(), buffer);
            }
            if !tab.icon.is_empty() {
                write(tab.icon, body, buffer);
                write(" ", body, buffer);
            }
            write(&tab.label, body, buffer);
            if !tab.count.is_empty() {
                write(" ", body, buffer);
                write(&tab.count, count, buffer);
            }
            if chosen {
                write(" ", body, buffer);
                write(CAP_RIGHT, self.styles.cap, buffer);
            } else {
                write("  ", Style::new(), buffer);
            }
        }
    }
}
