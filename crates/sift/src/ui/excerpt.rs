//! A few lines of a diff, drawn the way the viewer draws them and nothing else.

use std::path::Path;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::diff::{
    Align, Cells, FileDiff, Highlighting, Layout, Row, ScreenRow, Source, Viewport, unified,
};
use crate::theme::{Theme, Tints};
use crate::ui::rows::Rows;
use crate::ui::{Draw, Indicators, Mode, Presentation, Result};

/// Lines of a diff drawn as the viewer draws them and nothing else: no
/// cursor, no folds, no scrolling. For showing part of a diff inside
/// something else. Its lines are numbered from where it says they start.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Excerpt {
    diff: FileDiff,
    rows: Vec<Row>,
    old_syntax: Highlighting,
    new_syntax: Highlighting,
    presentation: Presentation,
    tints: Tints,
    first: (usize, usize),
}

impl Excerpt {
    pub fn new(
        old: Source,
        new: Source,
        path: &Path,
        presentation: Presentation,
        theme: &Theme,
    ) -> Result<Self> {
        let diff = FileDiff::compute_with(old, new, presentation.whitespace);
        let paired = Align { emphasis: presentation.emphasis, ..Align::default() }.rows(&diff);
        let rows = match presentation.mode {
            Mode::SideBySide => paired,
            Mode::Unified => unified(&paired),
        };
        let old_syntax = theme.syntax.highlight(&diff.old, path)?;
        let new_syntax = theme.syntax.highlight(&diff.new, path)?;

        Ok(Self {
            diff,
            rows,
            old_syntax,
            new_syntax,
            presentation,
            tints: theme.tints,
            first: (1, 1),
        })
    }

    pub fn of_hunk(
        hunk: &str,
        path: &Path,
        presentation: Presentation,
        theme: &Theme,
    ) -> Result<Self> {
        let mut lines = hunk.lines().peekable();
        let header = lines.next_if(|line| line.starts_with("@@")).unwrap_or_default();
        let start = |sign: char| {
            let range = header.split_whitespace().find_map(|word| word.strip_prefix(sign))?;

            range.split(',').next()?.parse::<usize>().ok()
        };
        let (mut old, mut new) = (Vec::new(), Vec::new());
        for line in lines {
            let mut characters = line.chars();
            let (before, after) = match characters.next() {
                Some('+') => (false, true),
                Some('-') => (true, false),
                Some('\\') => (false, false),
                _ => (true, true),
            };
            if before {
                old.push(characters.as_str());
            }
            if after {
                new.push(characters.as_str());
            }
        }
        let (old, new) = (Source::new(old.join("\n")), Source::new(new.join("\n")));
        let excerpt = Self::new(old, new, path, presentation, theme)?;

        Ok(excerpt.starting(start('-').unwrap_or(1).max(1), start('+').unwrap_or(1).max(1)))
    }

    #[must_use]
    pub fn starting(self, old: usize, new: usize) -> Self {
        Self { first: (old, new), ..self }
    }

    #[must_use]
    pub fn last(mut self, rows: usize) -> Self {
        let dropped = self.rows.len().saturating_sub(rows);
        self.rows.drain(..dropped);

        self
    }

    fn gutter(&self) -> u16 {
        if !self.presentation.line_numbers {
            return 0;
        }
        let widest =
            (self.first.0 + self.diff.old.len()).max(self.first.1 + self.diff.new.len()).max(1);

        u16::try_from(widest.to_string().len()).unwrap_or(u16::MAX)
    }

    fn marker(&self) -> u16 {
        u16::from(self.presentation.indicators != Indicators::None)
    }

    fn pane(&self, width: u16) -> u16 {
        let margin = self.gutter() + 1 + self.marker();
        match self.presentation.mode {
            Mode::SideBySide => width.saturating_sub(2 * margin + 1) / 2,
            Mode::Unified => width.saturating_sub(margin + self.gutter() + 1),
        }
    }

    fn laid(&self, width: u16) -> Vec<ScreenRow> {
        let layout = Layout {
            viewport: Viewport {
                width: usize::from(self.pane(width)),
                tab_width: self.presentation.tab_width,
                wrap: self.presentation.wrap,
                word_wrap: false,
                scroll: 0,
            },
            metric: &Cells,
            old_syntax: &self.old_syntax,
            new_syntax: &self.new_syntax,
        };

        layout.screen_rows(&self.diff, &self.rows)
    }
}

impl Draw for Excerpt {
    fn height(&self, width: u16) -> u16 {
        u16::try_from(self.laid(width).len()).unwrap_or(u16::MAX)
    }

    fn render(&self, area: Rect, buffer: &mut Buffer) {
        buffer.set_style(area, Style::new().bg(Color::from(self.tints.background)));
        let pane = self.pane(area.width);
        if pane == 0 {
            return;
        }
        let laid = self.laid(area.width);
        let mut rows = Rows {
            buffer,
            tints: self.tints,
            gutter: self.gutter(),
            marker: self.marker(),
            indicators: self.presentation.indicators,
            backgrounds: self.presentation.backgrounds,
            line_numbers: self.presentation.line_numbers,
            pane,
            left: area.x,
            width: area.width,
            first: self.first,
            origins: None,
        };
        for (y, painted) in (area.y..area.bottom()).zip(&laid) {
            let row = &self.rows[painted.row];
            match self.presentation.mode {
                Mode::SideBySide => rows.split_row(y, painted, row, None),
                Mode::Unified => rows.unified_row(y, painted, row, None),
            }
        }
    }
}
