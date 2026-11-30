//! A pull request's commits, listed under the days they were made on.

use hue::Rgb;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use crate::model::{CheckState, Commit};
use crate::page::Action;
use crate::ui::{Heading, Tab, ago, icon};

const MARGIN: u16 = 2;
const SHORT: usize = 7;
const CURSOR: &str = "▌";

/// The commits of a pull request under its heading, oldest first, with one
/// of them under the cursor.
#[derive(Clone, Debug)]
pub struct Commits {
    heading: Heading,
    listed: Vec<Commit>,
    cursor: usize,
    top: usize,
    now: Timestamp,
    area: Rect,
    body: Rect,
    rows: Vec<Option<usize>>,
}

impl Commits {
    pub fn new(heading: Heading) -> Self {
        Self {
            heading,
            listed: Vec::new(),
            cursor: 0,
            top: 0,
            now: Timestamp::now(),
            area: Rect::default(),
            body: Rect::default(),
            rows: Vec::new(),
        }
    }

    pub fn list(&mut self, heading: Heading, commits: Vec<Commit>) {
        self.heading = heading;
        self.listed = commits;
        self.cursor = self.cursor.min(self.listed.len().saturating_sub(1));
    }

    pub fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    pub fn len(&self) -> usize {
        self.listed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.listed.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Commit> {
        self.listed.get(index)
    }

    pub fn selected(&self) -> Option<(usize, &Commit)> {
        self.listed.get(self.cursor).map(|commit| (self.cursor, commit))
    }

    pub fn go(&mut self, index: usize) {
        self.cursor = index.min(self.listed.len().saturating_sub(1));
    }

    pub fn run(&mut self, action: Action) {
        let page = usize::from(self.body.height / 3).max(1);
        let last = self.listed.len().saturating_sub(1);
        match action {
            Action::Next => self.go(self.cursor + 1),
            Action::Previous => self.go(self.cursor.saturating_sub(1)),
            Action::HalfPageDown => self.go(self.cursor + page.div_ceil(2)),
            Action::HalfPageUp => self.go(self.cursor.saturating_sub(page.div_ceil(2))),
            Action::PageDown => self.go(self.cursor + page),
            Action::PageUp => self.go(self.cursor.saturating_sub(page)),
            Action::Top => self.go(0),
            Action::Bottom => self.go(last),
            _ => {}
        }
    }

    pub fn tab_at(&self, column: u16, row: u16) -> Option<Tab> {
        self.heading.tab_at(self.area, column, row)
    }

    pub fn click(&mut self, column: u16, row: u16) -> bool {
        if !self.body.contains(Position::new(column, row)) {
            return false;
        }
        let line = self.top + usize::from(row - self.body.y);
        let Some(index) = self.rows.get(line).copied().flatten() else {
            return false;
        };
        self.cursor = index;

        true
    }

    pub fn status(&self) -> String {
        match self.listed.len() {
            0 => "no commits".to_owned(),
            count => format!("commit {}/{count}", self.cursor + 1),
        }
    }

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn checked(&self, checks: Option<CheckState>) -> Option<Span<'static>> {
        let tints = self.heading.colors.tints;
        let (glyph, color) = match checks? {
            CheckState::Passed => (icon::PASSED, tints.added_text),
            CheckState::Failed => (icon::FAILED, tints.removed_text),
            CheckState::Pending | CheckState::Running => (icon::RUNNING, tints.attention),
            CheckState::Cancelled => (icon::CANCELLED, tints.muted),
            CheckState::Skipped => (icon::SKIPPED, tints.muted),
        };

        Some(Span::styled(glyph, Self::ink(color)))
    }

    fn lines(&self, width: usize) -> (Vec<Line<'static>>, Vec<Option<usize>>) {
        let tints = self.heading.colors.tints;
        let muted = Self::ink(tints.muted);
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let mut day = String::new();
        for (index, commit) in self.listed.iter().enumerate() {
            let made = commit.created.to_zoned_datetime(TimeZone::system()).strftime("%b %-d, %Y");
            let made = made.to_string();
            if made != day {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {}  ", icon::COMMIT), muted),
                    Span::styled(format!("Commits on {made}"), muted),
                ]));
                lines.push(Line::default());
                rows.extend([None, None]);
                day = made;
            }
            let chosen = index == self.cursor;
            let mark = if chosen { CURSOR } else { " " };
            let mark = Span::styled(format!(" {mark}  "), Self::ink(self.heading.colors.accent));
            let short: String = commit.id.chars().take(SHORT).collect();
            let room = width.saturating_sub(4 + SHORT + 2);
            let mut headline = commit.headline.clone();
            if Span::raw(headline.as_str()).width() > room {
                headline = headline.chars().take(room.saturating_sub(1)).collect();
                headline.push('…');
            }
            let gap = room.saturating_sub(Span::raw(headline.as_str()).width()) + 2;
            lines.push(Line::from(vec![
                mark.clone(),
                Span::styled(headline, Style::new().add_modifier(Modifier::BOLD)),
                Span::raw(" ".repeat(gap)),
                Span::styled(short, muted),
            ]));
            let mut about = vec![
                mark,
                Span::raw(format!(" {}", commit.author)),
                Span::styled(format!(" committed {}", ago(commit.created, self.now)), muted),
            ];
            if let Some(checked) = self.checked(commit.checks) {
                about.extend([Span::styled("  ·  ", muted), checked]);
            }
            lines.push(Line::from(about));
            lines.push(Line::default());
            rows.extend([Some(index), Some(index), None]);
        }

        (lines, rows)
    }
}

impl Widget for &mut Commits {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let tints = self.heading.colors.tints;
        let base = Style::new().bg(Color::from(tints.background)).fg(Color::from(tints.foreground));
        buffer.set_style(area, base);
        self.area = area;
        self.heading.draw(Tab::Commits, area, buffer);
        self.body = Rect {
            x: area.x + MARGIN - 1,
            y: area.y + (Heading::TALL + 1).min(area.height),
            width: area.width.saturating_sub(2 * (MARGIN - 1)),
            height: area.height.saturating_sub(Heading::TALL + 1),
        };
        if self.body.is_empty() {
            return;
        }
        let (lines, rows) = self.lines(usize::from(self.body.width));
        let tall = usize::from(self.body.height);
        let first = rows.iter().position(|row| *row == Some(self.cursor)).unwrap_or(0);
        if first < self.top + 2 {
            self.top = first.saturating_sub(2);
        }
        if first + 2 > self.top + tall {
            self.top = first + 2 - tall;
        }
        self.top = self.top.min(lines.len().saturating_sub(tall));
        for (line, y) in lines.iter().skip(self.top).zip(self.body.y..self.body.bottom()) {
            buffer.set_line(self.body.x, y, line, self.body.width);
        }
        if lines.is_empty() {
            let words = Line::styled("No commits yet", Commits::ink(tints.muted));
            buffer.set_line(self.body.x + MARGIN, self.body.y, &words, self.body.width);
        }
        self.rows = rows;
    }
}
