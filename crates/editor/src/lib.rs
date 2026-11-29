//! Text typed into a terminal screen: one line or many, wrapped at words, with styles the program lays over it.

mod editor;

pub use editor::Editor;

use ratatui::style::Style;

/// The styles the text is drawn in, so it takes the colours of the program
/// that shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Styles {
    pub base: Style,
    pub cursor: Style,
    pub selection: Style,
}

/// A line of the text, counted from zero, and a byte within it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub line: usize,
    pub byte: usize,
}

/// A style laid over the text's own from one place up to another. Where two
/// marks overlap, one must lie inside the other, and the higher layer shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mark {
    pub start: Place,
    pub end: Place,
    pub style: Style,
    pub layer: u8,
}
