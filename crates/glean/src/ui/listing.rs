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
    CheckState, Counts, Filter, Label, Mergeability, PullRequest, Repository, ReviewDecision,
    Standing, State,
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
pub(super) const CHANGES: u16 = 5;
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
const NEAR_THE_END: usize = 6;
const MOST_REVIEWERS: usize = 2;
const YOU: &str = "you";
const NAMES: usize = 36;

/// How far the list has got with GitHub.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
enum Progress {
    #[default]
    Loading,
    Loaded,
    Failed(String),
}

/// One filter's pull requests: the rows GitHub has sent for it so far, how
/// far along they are, and where its cursor and its view were left.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Tab {
    pull_requests: Vec<PullRequest>,
    more: bool,
    asked: bool,
    progress: Progress,
    awaiting: bool,
    cursor: usize,
    top: usize,
}

/// The list of pull requests as a screen: which repository and filter it
/// shows, the rows GitHub has sent so far, and the one under the cursor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Listing {
    repository: Repository,
    filter: Filter,
    offered: Vec<Filter>,
    tabs: [Tab; FILTERS.len()],
    counts: Option<Counts>,
    viewer: Option<String>,
    labels: Labels,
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
            offered: Filter::ALL.to_vec(),
            tabs: Default::default(),
            counts: None,
            viewer: None,
            labels: Labels::default(),
            visible: 1,
            area: Rect::default(),
            now: Timestamp::UNIX_EPOCH,
            colors,
        }
    }

    pub fn offer(&mut self, filters: &[Filter]) {
        if let Some(first) = filters.first() {
            self.offered = filters.to_vec();
            if !filters.contains(&self.filter) {
                self.filter = *first;
            }
        }
    }

    fn turned(&self, by: usize) -> Filter {
        let at = self.offered.iter().position(|offered| *offered == self.filter).unwrap_or(0);

        self.offered[(at + by) % self.offered.len()]
    }

    pub fn list(&mut self, filter: Filter, pull_requests: Vec<PullRequest>) {
        let tab = &mut self.tabs[slot(filter)];
        let held = tab.pull_requests.get(tab.cursor).map(|held| held.id.clone());
        let before = std::mem::replace(&mut tab.pull_requests, pull_requests);
        for listed in &mut tab.pull_requests {
            listed.standing = listed.standing.take().or_else(|| {
                before
                    .iter()
                    .find(|known| known.id == listed.id)
                    .and_then(|known| known.standing.clone())
            });
        }
        tab.asked = true;
        tab.progress = Progress::Loaded;
        tab.awaiting = true;
        tab.cursor = held
            .and_then(|id| tab.pull_requests.iter().position(|listed| listed.id == id))
            .unwrap_or_else(|| tab.cursor.min(tab.pull_requests.len().saturating_sub(1)));
    }

    pub fn extend(&mut self, filter: Filter, pull_requests: Vec<PullRequest>) {
        let tab = &mut self.tabs[slot(filter)];
        for pull_request in pull_requests {
            if !tab.pull_requests.iter().any(|listed| listed.id == pull_request.id) {
                tab.pull_requests.push(pull_request);
            }
        }
        tab.awaiting = true;
    }

    pub fn continues(&mut self, filter: Filter, more: bool) {
        self.tabs[slot(filter)].more = more;
    }

    pub fn wants_more(&self) -> bool {
        let tab = self.tab();

        tab.more && tab.cursor + NEAR_THE_END >= tab.pull_requests.len()
    }

    pub fn listed(&self, filter: Filter) -> usize {
        self.tabs[slot(filter)].pull_requests.len()
    }

    pub fn stand(&mut self, id: &str, standing: &Standing) {
        let listed = self.tabs.iter_mut().flat_map(|tab| &mut tab.pull_requests);
        for pull_request in listed.filter(|listed| listed.id == id) {
            pull_request.standing = Some(standing.clone());
        }
    }

    pub fn sign(&mut self, viewer: impl Into<String>) {
        self.viewer = Some(viewer.into());
    }

    pub fn label(&mut self, labels: Labels) {
        self.labels = labels;
    }

    pub fn count(&mut self, counts: Counts) {
        self.counts = Some(counts);
        for ((filter, _), tab) in FILTERS.iter().zip(&mut self.tabs) {
            if !tab.asked {
                let empty = counts.of(*filter) == 0;
                tab.progress = if empty { Progress::Loaded } else { Progress::Loading };
            }
        }
    }

    pub fn holds_nothing(&self, filter: Filter) -> bool {
        self.counts.is_some_and(|counts| counts.of(filter) == 0)
    }

    pub fn settle(&mut self, filter: Filter) {
        self.tabs[slot(filter)].awaiting = false;
    }

    pub fn waiting(&self) -> bool {
        let tab = self.tab();
        match tab.progress {
            Progress::Loading => true,
            Progress::Failed(_) => false,
            Progress::Loaded => {
                let ending = tab.more && tab.top + self.visible >= tab.pull_requests.len();
                let standing = tab.awaiting
                    && tab.pull_requests.iter().any(|listed| listed.standing.is_none());

                ending || standing
            }
        }
    }

    pub fn fail(&mut self, filter: Filter, reason: impl Into<String>) -> Option<String> {
        let tab = &mut self.tabs[slot(filter)];
        if tab.asked && tab.progress == Progress::Loaded {
            return Some(reason.into());
        }
        tab.asked = true;
        tab.progress = Progress::Failed(reason.into());

        None
    }

    pub const fn filter(&self) -> Filter {
        self.filter
    }

    fn tab(&self) -> &Tab {
        &self.tabs[slot(self.filter)]
    }

    pub fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    pub fn selected(&self) -> Option<&PullRequest> {
        let tab = self.tab();

        tab.pull_requests.get(tab.cursor)
    }

    pub fn status(&self) -> String {
        let tab = self.tab();
        let filter = FILTERS[slot(self.filter)].1;
        if tab.pull_requests.is_empty() {
            return filter.to_owned();
        }

        let listed = tab.pull_requests.len();
        let held = self.counts.map_or(listed, |counts| counts.of(self.filter).max(listed));

        format!("{filter} · {}/{held}", tab.cursor + 1)
    }

    pub fn run(&mut self, command: Command) {
        let (visible, at) = (self.visible, slot(self.filter));
        let tab = &mut self.tabs[at];
        let last = tab.pull_requests.len().saturating_sub(1);
        let half = (visible / 2).max(1);
        let cursor = match command {
            Command::Next => tab.cursor + 1,
            Command::Previous => tab.cursor.saturating_sub(1),
            Command::HalfPageDown => tab.cursor + half,
            Command::HalfPageUp => tab.cursor.saturating_sub(half),
            Command::PageDown => tab.cursor + visible,
            Command::PageUp => tab.cursor.saturating_sub(visible),
            Command::Top => 0,
            Command::Bottom => last,
            Command::NextFilter => {
                self.filter = self.turned(1);
                return;
            }
            Command::PreviousFilter => {
                self.filter = self.turned(self.offered.len() - 1);
                return;
            }
        };
        tab.cursor = cursor.min(last);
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
        let visible = self.visible;
        let tab = &mut self.tabs[slot(self.filter)];
        let coming = usize::from(tab.more && tab.cursor + 1 == tab.pull_requests.len());
        if tab.cursor < tab.top {
            tab.top = tab.cursor;
        }
        if tab.cursor + coming >= tab.top + visible {
            tab.top = tab.cursor + coming + 1 - visible;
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

        let tab = self.tab();
        if tab.progress == Progress::Loaded && !tab.pull_requests.is_empty() {
            let held = self.counts.map(|counts| counts.of(self.filter));
            let count = match (tab.pull_requests.len(), held) {
                (listed, Some(held)) if held > listed => format!("{listed} of {held}"),
                (1, _) => "1 pull request".to_owned(),
                (listed, _) => format!("{listed} pull requests"),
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
        let filters = Self::filters_at(area);
        self.filters().render(filters, buffer);
        let names = filters.y + 1;
        for x in filters.x..filters.right() {
            if names < filters.bottom() && icon::COUNTING.starts_with(buffer[(x, names)].symbol()) {
                buffer[(x, names)].set_style(self.shimmer(x, names));
            }
        }
    }

    fn filters(&self) -> tabs::Tabs {
        let tabs = self.offered.iter().map(|filter| {
            let count = self
                .counts
                .map_or_else(|| icon::COUNTING.to_owned(), |counts| counts.of(*filter).to_string());
            tabs::Tab::new(FILTERS[slot(*filter)].1).count(count)
        });

        tabs::Tabs {
            tabs: tabs.collect(),
            chosen: self.offered.iter().position(|offered| *offered == self.filter).unwrap_or(0),
            inset: 1,
            styles: self.colors.tabs(),
        }
    }

    fn filters_at(area: Rect) -> Rect {
        Rect {
            x: area.x + MARGIN,
            y: area.y + 1,
            width: area.width.saturating_sub(2 * MARGIN),
            height: area.height.saturating_sub(1).min(tabs::Tabs::TALL),
        }
    }

    pub fn click(&mut self, column: u16, row: u16) {
        if let Some(clicked) = self.filters().at(Self::filters_at(self.area), column, row) {
            self.filter = self.offered.get(clicked).copied().unwrap_or(self.filter);
            return;
        }
        let body = self.area.y + HEAD;
        if row < body || !(self.area.x..self.area.right()).contains(&column) {
            return;
        }
        let offset = usize::from(row - body);
        let at = self.tab().top + offset / SPACING;
        if offset % SPACING < 2 && at < self.tab().pull_requests.len() {
            self.tabs[slot(self.filter)].cursor = at;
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
        let tab = self.tab();
        let listed = tab.pull_requests.iter().enumerate().skip(tab.top);
        for ((index, pull_request), y) in listed.zip((area.y..area.bottom()).step_by(SPACING)) {
            let height = area.bottom().saturating_sub(y).min(2);
            let row = Rect { y, height, ..area };
            self.row(pull_request, index == tab.cursor, row, buffer);
        }
        let drawn = tab.pull_requests.len().saturating_sub(tab.top) * SPACING;
        let after = u16::try_from(drawn).unwrap_or(u16::MAX);
        if tab.more && after < area.height {
            let rest = Rect { y: area.y + after, height: area.height - after, ..area };
            self.skeleton(rest, buffer);
        }
        self.scrollbar(area, buffer);
    }

    fn scrollbar(&self, area: Rect, buffer: &mut Buffer) {
        let listed = self.tab().pull_requests.len();
        if listed <= self.visible || area.is_empty() {
            return;
        }
        let track = usize::from(area.height);
        let thumb = (track * self.visible / listed).max(1);
        let start = (track - thumb) * self.tab().top / (listed - self.visible);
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
        let mine = self.viewer.as_ref() == Some(&pull_request.author);
        pen.write(if mine { YOU } else { &pull_request.author }, Style::new());
        pen.skip(2);
        pen.icon(icon::BRANCH, self.muted());
        pen.write(&pull_request.head.name, self.muted());
        pen.write(" → ", Self::ink(self.colors.tints.gutter));
        pen.write(&pull_request.base.name, self.muted());
        for (words, color) in self.notes(pull_request) {
            pen.write("  ·  ", Self::ink(self.colors.tints.gutter));
            pen.write(&words, Self::ink(color));
        }
        pen.skip(2);
        match self.labels {
            Labels::Names => self.chips(&pull_request.labels, NAMES, &mut pen),
            Labels::Dots if selected => self.chips(&pull_request.labels, usize::MAX, &mut pen),
            Labels::Dots | Labels::Hidden => {}
        }
    }

    fn notes(&self, pull_request: &PullRequest) -> Vec<(String, Rgb)> {
        let open = pull_request.state == State::Open;
        let Some(standing) = pull_request.standing.as_ref().filter(|_| open) else {
            return Vec::new();
        };

        let mut notes = Vec::new();
        if standing.mergeability == Mergeability::Conflicting {
            notes.push(("conflicts".to_owned(), self.colors.tints.removed_text));
        }
        let asked = &standing.requested_reviewers;
        if asked.iter().any(|reviewer| Some(reviewer) == self.viewer.as_ref()) {
            notes.push((format!("waiting on {YOU}"), self.colors.tints.attention));
        } else if !asked.is_empty() {
            let named = asked.iter().take(MOST_REVIEWERS).cloned().collect::<Vec<_>>().join(", ");
            let rest = match asked.len().saturating_sub(MOST_REVIEWERS) {
                0 => String::new(),
                more => format!(" +{more}"),
            };
            notes.push((format!("waiting on {named}{rest}"), self.colors.tints.muted));
        }

        notes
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
        Pill::of(color, self.colors.tints.background)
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
            if self.tab().awaiting {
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

fn slot(filter: Filter) -> usize {
    FILTERS.iter().position(|(listed, _)| *listed == filter).expect("every filter has a tab")
}

fn roomy(area: Rect) -> bool {
    area.width >= INDENT + NARROWEST_TITLE + 2 + STANDING + MARGIN
}

pub(super) fn shares(added: usize, removed: usize) -> (usize, usize) {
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

        let tab = self.tab();
        match &tab.progress {
            Progress::Failed(reason) => {
                self.say(icon::TROUBLE, reason, self.colors.tints.removed_text, body, buffer);
            }
            Progress::Loading if tab.pull_requests.is_empty() => self.skeleton(body, buffer),
            Progress::Loaded if tab.pull_requests.is_empty() => {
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
