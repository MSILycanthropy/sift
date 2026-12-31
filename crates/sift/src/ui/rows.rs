//! The rows of a diff as they are painted: text with its numbers and markers, folds, and annotations.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::diff::{Decoration, Painted, Row, RowKind, ScreenRow, Side};
use crate::theme::Tints;
use crate::ui::Indicators;
use crate::ui::viewer::Origins;
use hue::Rgb;

/// One row of an annotation, ready to paint: where its box starts, what it
/// says, and how it is lit.
pub(super) struct Boxed<'a> {
    pub(super) at: u16,
    pub(super) across: u16,
    pub(super) divider: Option<u16>,
    pub(super) marker: &'static str,
    pub(super) text: Filling<'a>,
    pub(super) paper: Color,
    pub(super) ink: Color,
    pub(super) marker_ink: Color,
    pub(super) cursor: bool,
    pub(super) faded: bool,
}

/// What fills an annotation row after its marker: the heading, or one row of
/// the body as its host drew it.
pub(super) enum Filling<'a> {
    Heading(String),
    Body(&'a [ratatui::buffer::Cell]),
}

/// The two backgrounds a row is painted in: its tint, and the stronger tint
/// its intraline changes take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Wash {
    tint: Rgb,
    emphasis: Rgb,
}

pub(super) struct Rows<'a> {
    pub(super) buffer: &'a mut Buffer,
    pub(super) tints: Tints,
    pub(super) gutter: u16,
    pub(super) marker: u16,
    pub(super) indicators: Indicators,
    pub(super) backgrounds: bool,
    pub(super) line_numbers: bool,
    pub(super) pane: u16,
    pub(super) left: u16,
    pub(super) width: u16,
    pub(super) first: (usize, usize),
    pub(super) origins: Option<&'a Origins>,
}

impl Rows<'_> {
    pub(super) fn fold_row(&mut self, y: u16, hidden: usize, cursor: bool) {
        let (foreground, background) = if cursor {
            (self.tints.attention, self.tints.under_cursor(self.tints.filler))
        } else {
            (self.tints.muted, self.tints.filler)
        };
        let style = Style::new().fg(Color::from(foreground)).bg(Color::from(background));
        self.buffer.set_style(Rect::new(self.left, y, self.width, 1), style);
        let label = match hidden {
            1 => "⋯ 1 unchanged line".to_owned(),
            many => format!("⋯ {many} unchanged lines"),
        };
        self.buffer.set_stringn(
            self.left + self.gutter + 1,
            y,
            label,
            usize::from(self.width.saturating_sub(self.gutter + 1)),
            style,
        );
    }

    pub(super) fn annotation_row(&mut self, y: u16, boxed: &Boxed) {
        if let Some(divider) = boxed.divider {
            self.buffer.set_string(
                divider,
                y,
                "│",
                Style::new()
                    .fg(Color::from(self.tints.gutter))
                    .bg(Color::from(self.tints.background)),
            );
        }
        let pane = usize::from(boxed.across);
        let base = Style::new().bg(boxed.paper);

        self.buffer.set_style(Rect::new(boxed.at, y, boxed.across, 1), base);
        self.buffer.set_stringn(boxed.at, y, boxed.marker, pane, base.fg(boxed.marker_ink));
        match boxed.text {
            Filling::Heading(ref heading) => {
                self.buffer.set_stringn(
                    boxed.at + 2,
                    y,
                    heading,
                    pane.saturating_sub(2),
                    base.fg(boxed.ink).add_modifier(Modifier::BOLD),
                );
            }
            Filling::Body(cells) => self.body_row(boxed.at + 2, y, cells, boxed),
        }
    }

    fn body_row(&mut self, x: u16, y: u16, cells: &[ratatui::buffer::Cell], boxed: &Boxed) {
        for (x, cell) in (x..).zip(cells) {
            let Some(target) = self.buffer.cell_mut((x, y)) else {
                break;
            };
            *target = cell.clone();
            if target.symbol().contains(char::is_control) {
                target.set_symbol(" ");
            }
            if target.fg == Color::Reset {
                target.fg = boxed.ink;
            } else if boxed.faded {
                target.modifier.insert(Modifier::DIM);
            }
            if boxed.cursor || target.bg == Color::Reset {
                target.bg = boxed.paper;
            }
        }
    }

    pub(super) fn split_row(
        &mut self,
        y: u16,
        painted: &ScreenRow,
        row: &Row,
        cursor: Option<Side>,
    ) {
        let (mut old, mut new) = self.split_washes(row.kind);
        match cursor {
            Some(Side::Old) => old = self.under_cursor(old),
            Some(Side::New) => new = self.under_cursor(new),
            None => {}
        }
        let (old_number, new_number) = self.numbers(painted, row);

        let (old_change, new_change) = match row.kind {
            RowKind::Equal => (None, None),
            RowKind::Delete => (Some(Side::Old), None),
            RowKind::Insert => (None, Some(Side::New)),
            RowKind::Replace => (Some(Side::Old), Some(Side::New)),
        };

        self.number(self.left, y, old_number, old.tint, cursor == Some(Side::Old));
        let old_at = self.left + self.gutter + 1;
        self.indicator(old_at, y, old_change, old.tint, painted.continuation);
        self.text(old_at + self.marker, y, &painted.old, old);

        let divider = old_at + self.marker + self.pane;
        self.buffer.set_string(
            divider,
            y,
            "│",
            Style::new().fg(Color::from(self.tints.gutter)).bg(Color::from(self.tints.background)),
        );

        self.number(divider + 1, y, new_number, new.tint, cursor == Some(Side::New));
        let new_at = divider + self.gutter + 2;
        self.indicator(new_at, y, new_change, new.tint, painted.continuation);
        self.text(new_at + self.marker, y, &painted.new, new);
    }

    pub(super) fn unified_row(
        &mut self,
        y: u16,
        painted: &ScreenRow,
        row: &Row,
        cursor: Option<Side>,
    ) {
        let mut wash = self.unified_wash(row.kind);
        if cursor.is_some() {
            wash = self.under_cursor(wash);
        }
        let (old_number, new_number) = self.numbers(painted, row);

        self.number(self.left, y, old_number, wash.tint, cursor == Some(Side::Old));
        self.number(
            self.left + self.gutter + 1,
            y,
            new_number,
            wash.tint,
            cursor == Some(Side::New),
        );

        let change = match row.kind {
            RowKind::Equal => None,
            RowKind::Delete | RowKind::Replace => Some(Side::Old),
            RowKind::Insert => Some(Side::New),
        };
        let side = if row.old.line.is_some() { &painted.old } else { &painted.new };
        let at = self.left + 2 * (self.gutter + 1);
        self.indicator(at, y, change, wash.tint, painted.continuation);
        self.text(at + self.marker, y, side, wash);
    }

    pub(super) fn one_sided_row(
        &mut self,
        y: u16,
        painted: &ScreenRow,
        row: &Row,
        cursor: Option<Side>,
    ) {
        let mut wash = self.unified_wash(row.kind);
        if cursor.is_some() {
            wash = self.under_cursor(wash);
        }
        let (old_number, new_number) = self.numbers(painted, row);
        let (number, change, side) = if row.old.line.is_some() {
            (old_number, Side::Old, &painted.old)
        } else {
            (new_number, Side::New, &painted.new)
        };

        self.number(self.left, y, number, wash.tint, cursor.is_some());
        let at = self.left + self.gutter + 1;
        self.indicator(at, y, Some(change), wash.tint, painted.continuation);
        self.text(at + self.marker, y, side, wash);
    }

    pub(super) fn plain_row(
        &mut self,
        y: u16,
        painted: &ScreenRow,
        row: &Row,
        cursor: Option<Side>,
    ) {
        let mut wash = Wash { tint: self.tints.background, emphasis: self.tints.background };
        if cursor.is_some() {
            wash = self.under_cursor(wash);
        }
        let (_, number) = self.numbers(painted, row);

        self.number(self.left, y, number, wash.tint, cursor.is_some());
        self.text(self.left + self.gutter + 1, y, &painted.new, wash);
    }

    fn numbers(&self, painted: &ScreenRow, row: &Row) -> (Option<usize>, Option<usize>) {
        if painted.continuation {
            return (None, None);
        }

        let number = |side: Side, line: Option<usize>, first: usize| {
            line.map(|line| {
                self.origins.map_or(line, |origins| origins.written(side, line).start) + first
            })
        };

        (
            number(Side::Old, row.old.line, self.first.0),
            number(Side::New, row.new.line, self.first.1),
        )
    }

    fn under_cursor(&self, wash: Wash) -> Wash {
        Wash {
            tint: self.tints.under_cursor(wash.tint),
            emphasis: self.tints.under_cursor(wash.emphasis),
        }
    }

    fn split_washes(&self, kind: RowKind) -> (Wash, Wash) {
        let plain = Wash { tint: self.tints.background, emphasis: self.tints.background };
        let filler = Wash { tint: self.tints.filler, emphasis: self.tints.filler };
        let removed = self.changed(self.tints.removed, self.tints.removed_emphasis);
        let added = self.changed(self.tints.added, self.tints.added_emphasis);

        match kind {
            RowKind::Equal => (plain, plain),
            RowKind::Delete => (removed, filler),
            RowKind::Insert => (filler, added),
            RowKind::Replace => (removed, added),
        }
    }

    fn unified_wash(&self, kind: RowKind) -> Wash {
        match kind {
            RowKind::Equal => Wash { tint: self.tints.background, emphasis: self.tints.background },
            RowKind::Delete | RowKind::Replace => {
                self.changed(self.tints.removed, self.tints.removed_emphasis)
            }
            RowKind::Insert => self.changed(self.tints.added, self.tints.added_emphasis),
        }
    }

    fn changed(&self, tint: Rgb, emphasis: Rgb) -> Wash {
        let tint = if self.backgrounds { tint } else { self.tints.background };
        Wash { tint, emphasis }
    }

    fn number(&mut self, at: u16, y: u16, line: Option<usize>, tint: Rgb, cursor: bool) {
        let number =
            line.filter(|_| self.line_numbers).map_or_else(String::new, |line| line.to_string());
        let gutter = usize::from(self.gutter);
        let foreground = if cursor { self.tints.attention } else { self.tints.gutter };
        self.buffer.set_stringn(
            at,
            y,
            format!("{number:>gutter$} "),
            gutter + 1,
            Style::new().fg(Color::from(foreground)).bg(Color::from(tint)),
        );
    }

    fn indicator(&mut self, at: u16, y: u16, change: Option<Side>, tint: Rgb, continuation: bool) {
        if self.marker == 0 {
            return;
        }
        let symbol = match (self.indicators, change) {
            (Indicators::None, _) | (_, None) => " ",
            (Indicators::Bars, Some(_)) => "▎",
            (Indicators::Signs, Some(_)) if continuation => " ",
            (Indicators::Signs, Some(Side::Old)) => "-",
            (Indicators::Signs, Some(Side::New)) => "+",
        };
        let foreground = match change {
            Some(Side::Old) => self.tints.removed_text,
            Some(Side::New) | None => self.tints.added_text,
        };
        self.buffer.set_string(
            at,
            y,
            symbol,
            Style::new().fg(Color::from(foreground)).bg(Color::from(tint)),
        );
    }

    fn text(&mut self, at: u16, y: u16, painted: &Painted, wash: Wash) {
        self.buffer
            .set_style(Rect::new(at, y, self.pane, 1), Style::new().bg(Color::from(wash.tint)));

        let mut x = at;
        for run in &painted.runs {
            let background = if run.emphasis { wash.emphasis } else { wash.tint };
            let foreground = run.color.unwrap_or(self.tints.foreground);
            let remaining = usize::from(at + self.pane - x);
            (x, _) = self.buffer.set_stringn(
                x,
                y,
                &run.text,
                remaining,
                Style::new()
                    .fg(Color::from(foreground))
                    .bg(Color::from(background))
                    .add_modifier(modifier(run.decoration)),
            );
        }
    }
}

fn modifier(decoration: Decoration) -> Modifier {
    [
        (decoration.bold, Modifier::BOLD),
        (decoration.italic, Modifier::ITALIC),
        (decoration.underline, Modifier::UNDERLINED),
        (decoration.strikethrough, Modifier::CROSSED_OUT),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(Modifier::empty(), |modifiers, (_, modifier)| modifiers | modifier)
}
