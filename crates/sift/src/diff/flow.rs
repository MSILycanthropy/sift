//! Tab expansion, wrapping, horizontal scroll, and span slicing.

use super::align::{Cell, Row, Span};
use super::model::{FileDiff, Source};
use hue::Rgb;
use std::iter;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// How wide a grapheme cluster is, in the unit the frontend paints in.
pub trait Metric {
    fn advance(&self, grapheme: &str) -> usize;
}

/// Terminal cells: zero for combining marks, two for East Asian wide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cells;

impl Metric for Cells {
    fn advance(&self, grapheme: &str) -> usize {
        grapheme.width()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Viewport {
    pub width: usize,
    pub tab_width: usize,
    pub wrap: bool,
    pub scroll: usize,
}

impl Default for Viewport {
    fn default() -> Self {
        Self { width: 80, tab_width: 4, wrap: false, scroll: 0 }
    }
}

/// Everything the flow layer needs besides the diff itself.
pub struct Layout<'a, M> {
    pub viewport: Viewport,
    pub metric: &'a M,
    pub old_syntax: &'a Highlighting,
    pub new_syntax: &'a Highlighting,
}

impl<M: Metric> Layout<'_, M> {
    pub fn screen_rows(&self, diff: &FileDiff, rows: &[Row]) -> Vec<ScreenRow> {
        let painter = Painter { viewport: &self.viewport, metric: self.metric };
        let mut screen = Vec::with_capacity(rows.len());

        for (index, row) in rows.iter().enumerate() {
            let old = painter.side(&diff.old, &row.old, self.old_syntax);
            let new = painter.side(&diff.new, &row.new, self.new_syntax);

            for line in 0..old.len().max(new.len()).max(1) {
                screen.push(ScreenRow {
                    row: index,
                    continuation: line > 0,
                    old: old.get(line).cloned().unwrap_or_default(),
                    new: new.get(line).cloned().unwrap_or_default(),
                });
            }
        }
        screen
    }
}

/// What a highlight does to its text besides colouring it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a terminal attribute the others never constrain"
)]
pub struct Decoration {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

/// A byte range within a line, and the colour and decoration to paint it in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Highlight {
    pub span: Span,
    pub color: Rgb,
    pub decoration: Decoration,
}

/// One snapshot's syntax highlighting, indexed by line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Highlighting {
    lines: Vec<Vec<Highlight>>,
}

impl Highlighting {
    pub const EMPTY: Self = Self { lines: Vec::new() };

    pub fn new(lines: Vec<Vec<Highlight>>) -> Self {
        Self { lines }
    }

    pub fn line(&self, index: usize) -> &[Highlight] {
        self.lines.get(index).map_or(&[], Vec::as_slice)
    }
}

/// A stretch of text sharing one set of styles, so a renderer walks runs and
/// never indexes into the text itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: String,
    pub emphasis: bool,
    pub color: Option<Rgb>,
    pub decoration: Decoration,
}

/// One side of one painted row, ready to draw left to right.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Painted {
    pub runs: Vec<Run>,
    pub width: usize,
}

/// One row of the screen. A wrapped line produces several sharing a `row`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ScreenRow {
    pub row: usize,
    pub continuation: bool,
    pub old: Painted,
    pub new: Painted,
}

struct Painter<'a, M> {
    viewport: &'a Viewport,
    metric: &'a M,
}

impl<M: Metric> Painter<'_, M> {
    fn side(&self, source: &Source, cell: &Cell, syntax: &Highlighting) -> Vec<Painted> {
        let Some(line) = cell.line else {
            return Vec::new();
        };

        let layout = LineLayout::new(source.line(line), self.viewport.tab_width, self.metric);

        let windows = if self.viewport.wrap {
            layout.wrap(self.viewport.width)
        } else {
            let columns = self.viewport.scroll..self.viewport.scroll + self.viewport.width;
            iter::once(Window { indent: 0, columns }).collect()
        };

        let highlights = syntax.line(line);
        windows.into_iter().map(|window| layout.paint(window, &cell.emphasis, highlights)).collect()
    }
}

/// A stretch of a line's columns shown on one row, after `indent` blank cells.
struct Window {
    indent: usize,
    columns: Range<usize>,
}

/// A line measured out into columns, with tabs already resolved to spaces.
struct LineLayout {
    expanded: String,
    clusters: Vec<Cluster>,
    indent: usize,
    width: usize,
}

/// One grapheme cluster. Tab expansion produces several sharing a `byte`.
struct Cluster {
    byte: usize,
    expanded: Range<usize>,
    column: usize,
    advance: usize,
    class: Class,
}

/// What a grapheme allows of a row break beside it, as editors wrap code: after
/// spaces and closing punctuation, before opening brackets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Class {
    Space,
    BreakAfter,
    BreakBefore,
    #[default]
    Other,
}

impl Class {
    fn of(grapheme: &str) -> Self {
        if grapheme.chars().all(char::is_whitespace) {
            return Self::Space;
        }
        match grapheme {
            "}" | ")" | "]" | "?" | "|" | "/" | "&" | "." | "," | ";" | "\u{2019}" | "\u{201d}" => {
                Self::BreakAfter
            }
            "(" | "[" | "{" | "\u{2018}" | "\u{201c}" => Self::BreakBefore,
            _ => Self::Other,
        }
    }

    fn allows_break_between(previous: Self, next: Self) -> bool {
        let after = |class| matches!(class, Self::Space | Self::BreakAfter);
        next != Self::Space
            && ((after(previous) && !after(next))
                || (previous != Self::BreakBefore && next == Self::BreakBefore))
    }
}

impl LineLayout {
    fn new<M: Metric>(line: &str, tab_width: usize, metric: &M) -> Self {
        let mut expanded = String::with_capacity(line.len());
        let mut clusters = Vec::new();
        let mut column = 0;

        let mut push = |text: &str, byte: usize, column: usize, advance: usize| {
            let start = expanded.len();
            expanded.push_str(text);
            let class = Class::of(text);
            clusters.push(Cluster {
                byte,
                expanded: start..expanded.len(),
                column,
                advance,
                class,
            });
        };

        for (byte, grapheme) in line.grapheme_indices(true) {
            if grapheme == "\t" {
                let stop = ((column / tab_width) + 1) * tab_width;
                while column < stop {
                    push(" ", byte, column, 1);
                    column += 1;
                }
                continue;
            }
            let advance = metric.advance(grapheme).max(1);
            push(grapheme, byte, column, advance);
            column += advance;
        }

        let indent = clusters
            .iter()
            .find(|cluster| cluster.class != Class::Space)
            .map_or(column, |cluster| cluster.column);

        Self { expanded, clusters, indent, width: column }
    }

    fn wrap(&self, width: usize) -> Vec<Window> {
        if width == 0 || self.clusters.is_empty() {
            return iter::once(Window { indent: 0, columns: 0..0 }).collect();
        }

        let hanging = if self.indent <= width / 2 { self.indent } else { 0 };
        let mut windows = Vec::new();
        let mut indent = 0;
        let mut start = 0;
        let mut opening = None;
        let mut index = 0;
        while let Some(cluster) = self.clusters.get(index) {
            let previous = index.checked_sub(1).map_or(Class::Space, |at| self.clusters[at].class);
            if cluster.column > start.max(self.indent)
                && Class::allows_break_between(previous, cluster.class)
            {
                opening = Some(cluster.column);
            }

            let room = width - indent;
            let overflows = cluster.column + cluster.advance > start + room;
            if overflows && cluster.class != Class::Space && cluster.column > start {
                let end = opening.unwrap_or(cluster.column);
                windows.push(Window { indent, columns: start..end.min(start + room) });
                indent = hanging;
                start = end;
                opening = None;
                index = self.clusters.partition_point(|cluster| cluster.column < end);
                continue;
            }
            index += 1;
        }
        let room = width - indent;
        windows.push(Window { indent, columns: start..self.width.clamp(start, start + room) });
        windows
    }

    fn paint(&self, window: Window, emphasis: &[Span], highlights: &[Highlight]) -> Painted {
        let Window { indent, columns } = window;
        let mut runs: Vec<Run> = Vec::new();
        let mut width = indent;
        let mut highlight = 0;

        if indent > 0 {
            runs.push(Run { text: " ".repeat(indent), ..Run::default() });
        }

        for cluster in &self.clusters {
            while highlight < highlights.len() && highlights[highlight].span.end <= cluster.byte {
                highlight += 1;
            }

            let end = cluster.column + cluster.advance;
            if end <= columns.start || cluster.column >= columns.end {
                continue;
            }

            let emphasised =
                emphasis.iter().any(|span| cluster.byte >= span.start && cluster.byte < span.end);
            let found = highlights.get(highlight).filter(|found| cluster.byte >= found.span.start);
            let color = found.map(|found| found.color);
            let decoration = found.map(|found| found.decoration).unwrap_or_default();
            let straddles = cluster.column < columns.start || end > columns.end;
            let text = if straddles { " " } else { &self.expanded[cluster.expanded.clone()] };

            match runs.last_mut() {
                Some(run)
                    if run.emphasis == emphasised
                        && run.color == color
                        && run.decoration == decoration =>
                {
                    run.text.push_str(text);
                }
                _ => runs.push(Run {
                    text: text.to_owned(),
                    emphasis: emphasised,
                    color,
                    decoration,
                }),
            }
            width += if straddles { 1 } else { cluster.advance };
        }

        Painted { runs, width }
    }
}
