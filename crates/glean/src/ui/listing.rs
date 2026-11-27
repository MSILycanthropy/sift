//! The pull requests of a repository, two lines to each, under a cursor.

use hue::Rgb;
use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::Widget;

use crate::command::Command;
use crate::config::Labels;
use crate::model::{
    CheckState, Filter, Label, PullRequest, Repository, ReviewDecision, Standing, State,
};
use crate::ui::{Colors, Pill, ago, icon};

const FILTERS: [(Filter, &str); 5] = [
    (Filter::Open, "Open"),
    (Filter::Mine, "Mine"),
    (Filter::ReviewRequested, "Review requested"),
    (Filter::Drafts, "Drafts"),
    (Filter::Closed, "Closed"),
];

const HEAD: u16 = 5;
const SPACING: usize = 3;
const MARGIN: u16 = 1;
const INDENT: u16 = 5;
const NARROWEST_TITLE: u16 = 24;

const REVIEW: u16 = 19;
const SIZE: u16 = 11;
const CHANGES: u16 = 5;
const COMMENTS: u16 = 5;
const STANDING: u16 = 2 + 1 + REVIEW + 2 + SIZE + 1 + CHANGES + 2 + COMMENTS;

const BAR: &str = "▅";
const REVIEW_BAR: u16 = 14;
const SIZE_BAR: u16 = 8;
const TITLE_BARS: [u16; 5] = [38, 52, 30, 46, 34];
const ABOUT_BARS: [u16; 5] = [44, 36, 50, 40, 46];

const SWEEP: i64 = 2_000;
const GLOW: i64 = 22;
const FINE: i64 = 1_000;
const FAINTEST: i64 = 0x24;
const STRONGEST: i64 = 0x80;

const LABEL_GAP: usize = 1;
const MOST_DOTS: usize = 5;
const NAMES: usize = 36;

/// How far the list has got with GitHub.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
enum Progress {
    #[default]
    Loading,
    Loaded,
    Failed(String),
}

/// The list of pull requests as a screen: which repository and filter it
/// shows, the rows GitHub has sent so far, and the one under the cursor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Listing {
    repository: Repository,
    filter: Filter,
    pull_requests: Vec<PullRequest>,
    progress: Progress,
    awaiting: bool,
    labels: Labels,
    cursor: usize,
    top: usize,
    visible: usize,
    area: Rect,
    now: Timestamp,
    colors: Colors,
}

impl Listing {
    pub fn new(repository: Repository, filter: Filter, colors: Colors) -> Self {
        Self {
            repository,
            filter,
            pull_requests: Vec::new(),
            progress: Progress::Loading,
            awaiting: false,
            labels: Labels::default(),
            cursor: 0,
            top: 0,
            visible: 1,
            area: Rect::default(),
            now: Timestamp::UNIX_EPOCH,
            colors,
        }
    }

    pub fn list(&mut self, pull_requests: Vec<PullRequest>) {
        let held = self.selected().map(|pull_request| pull_request.id.clone());
        self.pull_requests = pull_requests;
        self.progress = Progress::Loaded;
        self.awaiting = true;
        self.cursor = held
            .and_then(|id| self.pull_requests.iter().position(|listed| listed.id == id))
            .unwrap_or(0);
    }

    pub fn stand(&mut self, id: &str, standing: Standing) {
        if let Some(pull_request) = self.pull_requests.iter_mut().find(|listed| listed.id == id) {
            pull_request.standing = Some(standing);
        }
    }

    pub fn label(&mut self, labels: Labels) {
        self.labels = labels;
    }

    pub fn settle(&mut self) {
        self.awaiting = false;
    }

    pub fn waiting(&self) -> bool {
        match self.progress {
            Progress::Loading => true,
            Progress::Failed(_) => false,
            Progress::Loaded => {
                self.awaiting && self.pull_requests.iter().any(|listed| listed.standing.is_none())
            }
        }
    }

    pub fn fail(&mut self, reason: impl Into<String>) {
        self.progress = Progress::Failed(reason.into());
    }

    pub fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    pub fn selected(&self) -> Option<&PullRequest> {
        self.pull_requests.get(self.cursor)
    }

    pub fn status(&self) -> String {
        let filter = FILTERS
            .iter()
            .find(|(filter, _)| *filter == self.filter)
            .map_or("", |(_, label)| label);
        if self.pull_requests.is_empty() {
            return filter.to_owned();
        }

        format!("{filter} · {}/{}", self.cursor + 1, self.pull_requests.len())
    }

    pub fn run(&mut self, command: Command) {
        let last = self.pull_requests.len().saturating_sub(1);
        let half = (self.visible / 2).max(1);
        self.cursor = match command {
            Command::Next => self.cursor + 1,
            Command::Previous => self.cursor.saturating_sub(1),
            Command::HalfPageDown => self.cursor + half,
            Command::HalfPageUp => self.cursor.saturating_sub(half),
            Command::PageDown => self.cursor + self.visible,
            Command::PageUp => self.cursor.saturating_sub(self.visible),
            Command::Top => 0,
            Command::Bottom => last,
        }
        .min(last);
    }

    pub fn repeated(&mut self, command: Command, count: Option<usize>) {
        let times = match command {
            Command::Top | Command::Bottom => 1,
            _ => count.unwrap_or(1),
        };
        for _ in 0..times {
            self.run(command);
        }
    }

    fn follow(&mut self) {
        if self.cursor < self.top {
            self.top = self.cursor;
        }
        if self.cursor >= self.top + self.visible {
            self.top = self.cursor + 1 - self.visible;
        }
    }

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn muted(&self) -> Style {
        Self::ink(self.colors.tints.muted)
    }

    fn shimmer(&self, x: u16, y: u16) -> Style {
        let across = i64::from(x.saturating_sub(self.area.x)) + i64::from(y - self.area.y);
        let span = i64::from(self.area.width) + i64::from(self.area.height) + 2 * GLOW;
        let lit = self.now.as_millisecond().rem_euclid(SWEEP) * span * FINE / SWEEP - GLOW * FINE;
        let reach = GLOW * FINE;
        let glow = (reach - (across * FINE - lit).abs()).max(0);
        let mix = FAINTEST + (STRONGEST - FAINTEST) * glow * glow / (reach * reach);
        let mix = u8::try_from(mix).expect("a mix between two bytes is a byte");

        Self::ink(self.colors.tints.background.blend(self.colors.tints.foreground, mix))
    }

    fn bar(&self, columns: std::ops::Range<u16>, y: u16, buffer: &mut Buffer) {
        let edge = self.area.right().saturating_sub(MARGIN);
        for x in columns.start..columns.end.min(edge) {
            buffer[(x, y)].set_symbol(BAR).set_style(self.shimmer(x, y));
        }
    }

    fn head(&self, area: Rect, buffer: &mut Buffer) {
        let limit = area.right().saturating_sub(MARGIN);
        let mut pen = Pen { buffer, x: area.x + 2, y: area.y, limit };
        pen.icon(icon::REPOSITORY, Self::ink(self.colors.accent));
        pen.write(&self.repository.owner, self.muted());
        pen.write("/", self.muted());
        pen.write(&self.repository.name, Style::new().add_modifier(Modifier::BOLD));

        if self.progress == Progress::Loaded && !self.pull_requests.is_empty() {
            let count = match self.pull_requests.len() {
                1 => "1 pull request".to_owned(),
                count => format!("{count} pull requests"),
            };
            let width = u16::try_from(count.len()).unwrap_or(u16::MAX);
            if pen.x + 2 + width <= limit {
                pen.x = limit - width;
                pen.write(&count, self.muted());
            }
        }

        if area.height < 4 {
            return;
        }
        let rule = area.y + 3;
        for x in area.x + MARGIN..limit {
            buffer[(x, rule)].set_symbol("─").set_style(Self::ink(self.colors.tints.gutter));
        }
        let accent = Color::from(self.colors.accent);
        let chosen = Style::new()
            .bg(accent)
            .fg(Color::from(self.colors.tints.background))
            .add_modifier(Modifier::BOLD);
        let mut pen = Pen { buffer, x: area.x + MARGIN, y: area.y + 2, limit };
        for (filter, label) in FILTERS {
            if filter == self.filter {
                pen.write(icon::CAP_LEFT, Style::new().fg(accent));
                pen.write(" ", chosen);
                pen.write(label, chosen);
                pen.write(" ", chosen);
                pen.write(icon::CAP_RIGHT, Style::new().fg(accent));
            } else {
                pen.skip(2);
                pen.write(label, self.muted());
                pen.skip(2);
            }
        }
    }

    fn skeleton(&self, area: Rect, buffer: &mut Buffer) {
        let edge = area.right().saturating_sub(MARGIN);
        let roomy = roomy(area);
        let limit = if roomy { edge.saturating_sub(STANDING + 2) } else { edge };
        let x = area.x + INDENT;
        for (slot, y) in (area.y..area.bottom()).step_by(SPACING).enumerate() {
            let pattern = slot % TITLE_BARS.len();
            self.bar(area.x + 3..area.x + 4, y, buffer);
            self.bar(x..(x + TITLE_BARS[pattern]).min(limit), y, buffer);
            if roomy {
                self.awaited(edge - STANDING, y, buffer);
            }
            if y + 1 < area.bottom() {
                self.bar(x..x + ABOUT_BARS[pattern], y + 1, buffer);
            }
        }
    }

    fn rows(&self, area: Rect, buffer: &mut Buffer) {
        let listed = self.pull_requests.iter().enumerate().skip(self.top);
        for ((index, pull_request), y) in listed.zip((area.y..area.bottom()).step_by(SPACING)) {
            let height = area.bottom().saturating_sub(y).min(2);
            let row = Rect { y, height, ..area };
            self.row(pull_request, index == self.cursor, row, buffer);
        }
        self.scrollbar(area, buffer);
    }

    fn scrollbar(&self, area: Rect, buffer: &mut Buffer) {
        let listed = self.pull_requests.len();
        if listed <= self.visible || area.is_empty() {
            return;
        }
        let track = usize::from(area.height);
        let thumb = (track * self.visible / listed).max(1);
        let start = (track - thumb) * self.top / (listed - self.visible);
        let x = area.right() - 1;
        for row in start..(start + thumb).min(track) {
            let y = area.y + u16::try_from(row).expect("a row of the track fits the screen");
            buffer[(x, y)].set_symbol(icon::THUMB).set_style(Self::ink(self.colors.tints.gutter));
        }
    }

    fn row(&self, pull_request: &PullRequest, selected: bool, area: Rect, buffer: &mut Buffer) {
        if selected {
            let wash = self.colors.tints.under_cursor(self.colors.tints.background);
            buffer.set_style(area, Style::new().bg(Color::from(wash)));
            for y in area.y..area.bottom() {
                buffer[(area.x + MARGIN, y)]
                    .set_symbol("▌")
                    .set_style(Self::ink(self.colors.accent));
            }
        }

        let edge = area.right().saturating_sub(MARGIN);
        let roomy = roomy(area);
        let limit = if roomy { edge - STANDING - 2 } else { edge };

        let (glyph, color) = self.state(pull_request.state);
        let mut pen = Pen { buffer, x: area.x + 3, y: area.y, limit };
        pen.icon(glyph, Self::ink(color));
        let dotted = self.labels == Labels::Dots;
        let dots = if dotted { pull_request.labels.len().min(MOST_DOTS) } else { 0 };
        let undotted = match pull_request.labels.len() - dots {
            more if dotted && more > 0 => format!("+{more}"),
            _ => String::new(),
        };
        let counted = if undotted.is_empty() { 0 } else { undotted.len() + 1 };
        let trailing = if dots == 0 { 0 } else { 1 + 2 * dots + counted };
        let trailing = u16::try_from(trailing).expect("a few dots fit any row");
        pen.limit = limit.saturating_sub(trailing).max(pen.x);
        pen.write(&pull_request.title, Style::new().add_modifier(Modifier::BOLD));
        pen.limit = limit;
        pen.skip(1);
        for label in pull_request.labels.iter().take(dots) {
            pen.skip(1);
            pen.write(icon::LABEL, Self::ink(self.pill(label.color).ink));
        }
        pen.skip(1);
        pen.write(&undotted, self.muted());
        if roomy {
            self.standing(pull_request, edge - STANDING, area.y, buffer);
        }

        if area.height < 2 {
            return;
        }
        let mut pen = Pen { buffer, x: area.x + INDENT, y: area.y + 1, limit: edge };
        pen.write(&format!("#{}", pull_request.number), Self::ink(self.colors.accent));
        pen.write(&format!(" opened {} by ", ago(pull_request.created, self.now)), self.muted());
        pen.write(&pull_request.author, Style::new());
        pen.skip(2);
        pen.icon(icon::BRANCH, self.muted());
        pen.write(&pull_request.head.name, self.muted());
        pen.write(" → ", Self::ink(self.colors.tints.gutter));
        pen.write(&pull_request.base.name, self.muted());
        pen.skip(2);
        match self.labels {
            Labels::Names => self.chips(&pull_request.labels, NAMES, &mut pen),
            Labels::Dots if selected => self.chips(&pull_request.labels, usize::MAX, &mut pen),
            Labels::Dots | Labels::Hidden => {}
        }
    }

    fn chips(&self, labels: &[Label], most: usize, pen: &mut Pen) {
        let room = pen.room().min(most);
        let widths: Vec<usize> =
            labels.iter().map(|label| Span::raw(label.name.as_str()).width() + 2).collect();
        let rest = |kept: usize| match labels.len() - kept {
            0 => String::new(),
            more => format!("+{more}"),
        };
        let wide = |kept: usize| {
            let pills = kept + usize::from(kept < labels.len());
            let rest = rest(kept);
            let rest = if rest.is_empty() { 0 } else { rest.len() + 2 };

            widths[..kept].iter().sum::<usize>() + rest + LABEL_GAP * pills.saturating_sub(1)
        };
        let Some(kept) = (0..=labels.len()).rev().find(|kept| wide(*kept) <= room) else {
            return;
        };

        pen.x = pen.limit - u16::try_from(wide(kept)).expect("the pills kept fit the row");
        let gap = u16::try_from(LABEL_GAP).expect("the gap between pills is small");
        for label in &labels[..kept] {
            let pill = self.pill(label.color);
            pen.chip(&label.name, pill.ground, pill.ink);
            pen.skip(gap);
        }
        let rest = rest(kept);
        if !rest.is_empty() {
            pen.chip(&rest, self.colors.tints.gutter, self.colors.tints.foreground);
        }
    }

    fn pill(&self, color: Rgb) -> Pill {
        Pill::of(color, self.colors.tints.background, self.colors.tints.foreground)
    }

    fn awaited(&self, x: u16, y: u16, buffer: &mut Buffer) {
        let size = x + 3 + REVIEW + 2 + SIZE;
        self.bar(x..x + 1, y, buffer);
        self.bar(x + 3..x + 3 + REVIEW_BAR, y, buffer);
        self.bar(size - SIZE_BAR..size, y, buffer);
        self.bar(size + 1..size + 1 + CHANGES, y, buffer);
    }

    fn standing(&self, pull_request: &PullRequest, x: u16, y: u16, buffer: &mut Buffer) {
        let added = Self::ink(self.colors.tints.added_text);
        let removed = Self::ink(self.colors.tints.removed_text);
        let waiting = Self::ink(self.colors.tints.attention);
        let limit = x + STANDING;

        if pull_request.comments > 0 {
            let mut pen = Pen { buffer, x: limit - COMMENTS, y, limit };
            pen.icon(icon::COMMENT, self.muted());
            pen.write(&pull_request.comments.to_string(), self.muted());
        }
        let Some(standing) = &pull_request.standing else {
            if self.awaiting {
                self.awaited(x, y, buffer);
            }
            return;
        };

        let checks = match standing.checks {
            Some(CheckState::Passed) => Some((icon::PASSED, added)),
            Some(CheckState::Failed) => Some((icon::FAILED, removed)),
            Some(CheckState::Pending | CheckState::Running) => Some((icon::RUNNING, waiting)),
            Some(CheckState::Cancelled) => Some((icon::CANCELLED, self.muted())),
            Some(CheckState::Skipped) => Some((icon::SKIPPED, self.muted())),
            None => None,
        };
        if let Some((glyph, style)) = checks {
            buffer[(x, y)].set_symbol(glyph).set_style(style);
        }

        let review = match standing.review_decision {
            Some(ReviewDecision::Approved) => Some((icon::APPROVED, "approved", added)),
            Some(ReviewDecision::ChangesRequested) => {
                Some((icon::CHANGES_REQUESTED, "changes requested", removed))
            }
            Some(ReviewDecision::ReviewRequired) => {
                Some((icon::REVIEW_REQUIRED, "review required", waiting))
            }
            None => None,
        };
        if let Some((glyph, words, style)) = review {
            let mut pen = Pen { buffer, x: x + 3, y, limit: x + 3 + REVIEW };
            pen.icon(glyph, style);
            pen.write(words, style);
        }

        let plus = format!("+{}", standing.added);
        let minus = format!("−{}", standing.removed);
        let width = Span::raw(plus.as_str()).width() + 1 + Span::raw(minus.as_str()).width();
        let end = x + 3 + REVIEW + 2 + SIZE;
        let start = end.saturating_sub(u16::try_from(width).unwrap_or(SIZE)).max(end - SIZE);
        let mut pen = Pen { buffer, x: start, y, limit: end };
        pen.write(&plus, added);
        pen.skip(1);
        pen.write(&minus, removed);

        let (grown, shrunk) = shares(standing.added, standing.removed);
        let styles = std::iter::repeat_n(added, grown)
            .chain(std::iter::repeat_n(removed, shrunk))
            .chain(std::iter::repeat(Self::ink(self.colors.tints.gutter)));
        for (column, style) in (end + 1..end + 1 + CHANGES).zip(styles) {
            buffer[(column, y)].set_symbol(icon::CHANGE).set_style(style);
        }
    }

    fn state(&self, state: State) -> (&'static str, Rgb) {
        match state {
            State::Open => (icon::OPEN, self.colors.tints.added_text),
            State::Draft => (icon::DRAFT, self.colors.tints.muted),
            State::Merged => (icon::MERGED, self.colors.merged),
            State::Closed => (icon::CLOSED, self.colors.tints.removed_text),
        }
    }

    fn say(&self, glyph: &str, words: &str, color: Rgb, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let limit = area.right().saturating_sub(MARGIN);
        let wide = u16::try_from(Span::raw(words).width() + 2).unwrap_or(u16::MAX);
        let x = area.x + area.width.saturating_sub(wide) / 2;
        let y = area.y + (area.height / 3).min(area.height - 1);
        let mut pen = Pen { buffer, x: x.max(area.x + MARGIN), y, limit };
        pen.icon(glyph, Self::ink(color));
        pen.write(words, self.muted());
    }
}

fn roomy(area: Rect) -> bool {
    area.width >= INDENT + NARROWEST_TITLE + 2 + STANDING + MARGIN
}

fn shares(added: usize, removed: usize) -> (usize, usize) {
    let cells = usize::from(CHANGES);
    let total = added + removed;
    if total == 0 {
        return (0, 0);
    }
    let floor = |part: usize| if part == 0 { 0 } else { (part * cells / total).max(1) };
    let (grown, shrunk) = (floor(added), floor(removed));
    if grown + shrunk > cells {
        return if grown > shrunk { (cells - shrunk, shrunk) } else { (grown, cells - grown) };
    }

    (grown, shrunk)
}

impl Widget for &mut Listing {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        self.area = area;
        let base = Style::new()
            .bg(Color::from(self.colors.tints.background))
            .fg(Color::from(self.colors.tints.foreground));
        buffer.set_style(area, base);
        self.head(area, buffer);

        let body = Rect {
            y: area.y + HEAD.min(area.height),
            height: area.height.saturating_sub(HEAD),
            ..area
        };
        self.visible = ((usize::from(body.height) + 1) / SPACING).max(1);
        self.follow();

        match &self.progress {
            Progress::Failed(reason) => {
                self.say(icon::TROUBLE, reason, self.colors.tints.removed_text, body, buffer);
            }
            Progress::Loading if self.pull_requests.is_empty() => self.skeleton(body, buffer),
            Progress::Loaded if self.pull_requests.is_empty() => {
                let words = "No pull requests here";
                self.say(icon::NOTHING, words, self.colors.tints.muted, body, buffer);
            }
            Progress::Loading | Progress::Loaded => self.rows(body, buffer),
        }
    }
}

/// Where the next words of a row go, and the column they stop before. Words
/// too long for the room left are cut with an ellipsis.
struct Pen<'buffer> {
    buffer: &'buffer mut Buffer,
    x: u16,
    y: u16,
    limit: u16,
}

impl Pen<'_> {
    fn room(&self) -> usize {
        usize::from(self.limit.saturating_sub(self.x))
    }

    fn write(&mut self, words: &str, style: Style) {
        let room = self.room();
        if room == 0 {
            return;
        }
        if Span::raw(words).width() <= room {
            (self.x, _) = self.buffer.set_stringn(self.x, self.y, words, room, style);
            return;
        }
        (self.x, _) = self.buffer.set_stringn(self.x, self.y, words, room - 1, style);
        (self.x, _) = self.buffer.set_stringn(self.x, self.y, "…", 1, style);
    }

    fn chip(&mut self, words: &str, ground: Rgb, ink: Rgb) {
        let cap = Style::new().fg(Color::from(ground));
        self.write(icon::CAP_LEFT, cap);
        self.write(words, Style::new().fg(Color::from(ink)).bg(Color::from(ground)));
        self.write(icon::CAP_RIGHT, cap);
    }

    fn icon(&mut self, glyph: &str, style: Style) {
        self.write(glyph, style);
        self.skip(1);
    }

    fn skip(&mut self, columns: u16) {
        self.x = self.x.saturating_add(columns).min(self.limit);
    }
}
