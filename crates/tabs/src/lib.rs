//! A row of tabs along a terminal screen: the chosen one a filled box open onto the rule under the
//! row, the rest plain, each with what it holds, and a way to ask which tab a click landed on.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::Widget;

const PADDING: u16 = 2;

/// The styles a row of tabs is drawn in, so it takes the colours of the
/// program that shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Styles {
    pub chosen: Style,
    pub edge: Style,
    pub idle: Style,
    pub count: Style,
    pub rule: Style,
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

/// A row of tabs, one of them chosen, three rows tall: the top of the chosen
/// tab, the names, and a rule across the whole width that the chosen tab
/// opens onto. The first tab sits `inset` columns in from the rule's start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tabs {
    pub tabs: Vec<Tab>,
    pub chosen: usize,
    pub inset: u16,
    pub styles: Styles,
}

impl Tabs {
    pub const TALL: u16 = 3;

    pub fn width(&self) -> u16 {
        self.tabs.iter().map(Tab::width).sum()
    }

    pub fn at(&self, area: Rect, column: u16, row: u16) -> Option<usize> {
        let names = Self::names(area);
        if row != names || area.is_empty() {
            return None;
        }
        let mut x = area.x.saturating_add(self.inset);
        for (index, tab) in self.tabs.iter().enumerate() {
            let end = x.saturating_add(tab.width()).min(area.right());
            if (x..end).contains(&column) {
                return (!tab.inert).then_some(index);
            }
            x = end;
        }

        None
    }

    fn names(area: Rect) -> u16 {
        area.y + u16::from(area.height > 1)
    }

    fn frame(&self, area: Rect, start: u16, end: u16, closed: bool, buffer: &mut Buffer) {
        let last = end.saturating_sub(1);
        if area.height > 1 {
            for x in (start..end).filter(|x| (area.x..area.right()).contains(x)) {
                let symbol = if x == start {
                    "╭"
                } else if x == last && closed {
                    "╮"
                } else {
                    "─"
                };
                buffer[(x, area.y)].set_symbol(symbol).set_style(self.styles.edge);
            }
        }
        if area.height < Self::TALL {
            return;
        }
        for x in area.x..area.right() {
            let (symbol, style) = if x == start {
                ("╯", self.styles.edge)
            } else if x == last && closed {
                ("╰", self.styles.edge)
            } else if (start..end).contains(&x) {
                (" ", Style::new())
            } else {
                ("─", self.styles.rule)
            };
            buffer[(x, area.y + 2)].set_symbol(symbol).set_style(style);
        }
    }
}

impl Widget for &Tabs {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let y = Tabs::names(area);
        let mut x = area.x.saturating_add(self.inset).min(area.right());
        let mut framed = (area.right(), area.right());
        let mut closed = false;
        let mut write = |text: &str, style: Style, buffer: &mut Buffer| {
            let room = usize::from(area.right().saturating_sub(x));
            (x, _) = buffer.set_stringn(x, y, text, room, style);
            x
        };
        for (index, tab) in self.tabs.iter().enumerate() {
            let chosen = index == self.chosen;
            let (body, count) = if chosen {
                (self.styles.chosen, self.styles.chosen.remove_modifier(Modifier::BOLD))
            } else {
                (self.styles.idle, self.styles.count)
            };
            if chosen {
                framed.0 = write("│", self.styles.edge, buffer).saturating_sub(1);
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
                let before = write(" ", body, buffer);
                framed.1 = write("│", self.styles.edge, buffer);
                closed = framed.1 > before;
            } else {
                write("  ", Style::new(), buffer);
            }
        }
        self.frame(area, framed.0, framed.1, closed, buffer);
    }
}
