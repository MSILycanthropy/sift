//! One pull request's page: its title and state, the timeline of what was said and done, and who and what it waits on.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use hue::Rgb;
use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use sift::diff::Source;
use sift::syntax::Syntax;
use sift::ui::{Indicators, Presentation};

use crate::model::{
    Activity, Change, ChangeKind, Check, CheckState, Commit, Details, Mergeability, Placement,
    PullRequest, Repository, ReviewDecision, ReviewState, Role, State, Thread,
};
use crate::page::{self, Action};
use crate::ui::{Colors, Heading, Markdown, Pill, Reading, Subject, Tab, ago, icon};

const MARGIN: u16 = 2;
const SIDEBAR: u16 = 30;
const WIDEST: u16 = 96;
const NARROWEST_WITH_SIDEBAR: u16 = 100;
const NARROWEST: u16 = 24;
const TAB: &str = "    ";
const RAIL: &str = "│ ";
const RAILED: usize = 2;
const YOURSELF: &str = "yourself";
const HASH: usize = 7;
const EXCERPT: usize = 4;
const MOST_CHECKS: usize = 12;
const SWEEP: i64 = 2_000;
const GLOW: i64 = 22;
const FAINTEST: i64 = 0x24;
const STRONGEST: i64 = 0x80;

/// How far the page has got with GitHub.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
enum Progress {
    #[default]
    Loading,
    Loaded,
    Failed(String),
}

/// Something said on the pull request: who said it, how, and the pills that
/// say what they are to it. A review's threads follow it as entries of their own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Post {
    author: String,
    did: &'static str,
    at: Option<Timestamp>,
    state: Option<ReviewState>,
    body: String,
    tags: Vec<&'static str>,
}

/// Something on the timeline a click presses: the lines and columns of the
/// timeline it covers, the entry it belongs to, and what pressing it does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Button {
    entry: usize,
    lines: Range<usize>,
    columns: Range<usize>,
    action: Action,
}

/// One stop of the cursor on the timeline.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Entry {
    Post(Post),
    Thread(Thread),
    Verdict { author: String, state: ReviewState, at: Option<Timestamp> },
    Commit(Commit),
    Change(Change),
    Merge,
}

/// A pull request's page as a screen: what the list knew of it, everything
/// loaded since, and where the cursor and the view are on its timeline.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Conversation {
    repository: Repository,
    pull_request: PullRequest,
    details: Details,
    progress: Progress,
    entries: Vec<Entry>,
    folded: Vec<bool>,
    resolved: bool,
    cursor: usize,
    top: usize,
    follow: bool,
    starts: Vec<usize>,
    drawn: usize,
    height: usize,
    area: Rect,
    main: Rect,
    keys: (String, String),
    buttons: Vec<Button>,
    hover: Option<Position>,
    viewer: Option<String>,
    now: Timestamp,
    colors: Colors,
    syntax: Syntax,
    written: BTreeMap<(u64, usize), Vec<Line<'static>>>,
    presentation: Presentation,
    quoted: BTreeMap<u64, Vec<Line<'static>>>,
}

impl Conversation {
    pub fn new(repository: Repository, pull_request: PullRequest, colors: Colors) -> Self {
        Self {
            repository,
            pull_request,
            details: Details::default(),
            progress: Progress::Loading,
            entries: Vec::new(),
            folded: Vec::new(),
            resolved: true,
            cursor: 0,
            top: 0,
            follow: true,
            starts: Vec::new(),
            drawn: 0,
            height: 1,
            area: Rect::default(),
            main: Rect::default(),
            keys: (String::new(), String::new()),
            buttons: Vec::new(),
            hover: None,
            viewer: None,
            now: Timestamp::UNIX_EPOCH,
            colors,
            syntax: Syntax::default(),
            written: BTreeMap::new(),
            presentation: Presentation::default(),
            quoted: BTreeMap::new(),
        }
    }

    pub fn highlight(&mut self, syntax: Syntax) {
        self.syntax = syntax;
        self.written.clear();
        self.quoted.clear();
    }

    pub fn present(&mut self, presentation: Presentation) {
        self.presentation = presentation;
        self.quoted.clear();
    }

    pub fn load(&mut self, details: Details) {
        self.entries = self.arranged(&details);
        self.folded.resize(self.entries.len(), false);
        self.cursor = self.cursor.min(self.entries.len().saturating_sub(1));
        self.details = details;
        self.written.clear();
        self.progress = Progress::Loaded;
        self.follow = true;
    }

    pub fn fail(&mut self, reason: impl Into<String>) -> Option<String> {
        if self.progress == Progress::Loaded {
            return Some(reason.into());
        }
        self.progress = Progress::Failed(reason.into());

        None
    }

    pub fn sign(&mut self, viewer: impl Into<String>) {
        self.viewer = Some(viewer.into());
    }

    pub fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    pub const fn pull_request(&self) -> &PullRequest {
        &self.pull_request
    }

    pub fn status(&self) -> String {
        let state = match self.pull_request.state {
            State::Open => "Open",
            State::Draft => "Draft",
            State::Merged => "Merged",
            State::Closed => "Closed",
        };
        let number = self.pull_request.number;
        if self.entries.is_empty() {
            return format!("#{number} {state}");
        }

        let place = format!("#{number} {state} · {}/{}", self.cursor + 1, self.entries.len());
        match self.pending_comments() {
            0 if self.details.pending.is_none() => place,
            pending => format!("{place} · review pending ({pending})"),
        }
    }

    pub fn run(&mut self, action: Action) {
        let last = self.entries.len().saturating_sub(1);
        let (start, end) = self.span(self.cursor);
        let page = self.height.saturating_sub(2).max(1);
        let furthest = self.drawn.saturating_sub(self.height);
        match action {
            Action::Next if end > self.top + self.height => {
                self.top = (self.top + page).min(end.saturating_sub(self.height));
            }
            Action::Next => self.go(self.cursor + 1),
            Action::Previous if start < self.top => {
                self.top = self.top.saturating_sub(page).max(start);
            }
            Action::Previous => self.go(self.cursor.saturating_sub(1)),
            Action::HalfPageDown => self.scroll((self.top + self.height / 2).min(furthest)),
            Action::HalfPageUp => self.scroll(self.top.saturating_sub(self.height / 2)),
            Action::PageDown => self.scroll((self.top + page).min(furthest)),
            Action::PageUp => self.scroll(self.top.saturating_sub(page)),
            Action::Top => self.go(0),
            Action::Bottom => self.go(last),
            Action::Fold => {
                if let Some(folded) = self.folded.get_mut(self.cursor) {
                    *folded = !*folded;
                }
                self.follow = true;
            }
            Action::Resolved => {
                self.resolved = !self.resolved;
                self.follow = true;
            }
            Action::Comment
            | Action::Reply
            | Action::Resolve
            | Action::Submit
            | Action::Approve
            | Action::Delete
            | Action::Files
            | Action::Browse
            | Action::Reload
            | Action::Palette
            | Action::Back
            | Action::Quit => {}
        }
    }

    fn go(&mut self, entry: usize) {
        self.cursor = entry.min(self.entries.len().saturating_sub(1));
        self.follow = true;
    }

    fn scroll(&mut self, top: usize) {
        self.top = top;
        self.cursor = self.starts.iter().position(|start| *start >= top).unwrap_or(self.cursor);
        self.follow = false;
    }

    fn span(&self, entry: usize) -> (usize, usize) {
        let start = self.starts.get(entry).copied().unwrap_or(0);
        let end = self.starts.get(entry + 1).map_or(self.drawn, |next| next.saturating_sub(1));

        (start, end.max(start))
    }

    fn arranged(&self, details: &Details) -> Vec<Entry> {
        let opening = Post {
            author: self.pull_request.author.clone(),
            did: "opened this",
            at: Some(self.pull_request.created),
            state: None,
            body: details.body.clone(),
            tags: tagged(details.role, false),
        };
        let mut entries = vec![Entry::Post(opening)];
        let mut placed: Vec<&str> = Vec::new();
        for activity in &details.timeline {
            match activity {
                Activity::Comment(comment) => {
                    let author = comment.author == self.pull_request.author;
                    entries.push(Entry::Post(Post {
                        author: comment.author.clone(),
                        did: "commented",
                        at: Some(comment.created),
                        state: None,
                        body: comment.body.clone(),
                        tags: tagged(comment.role, author),
                    }));
                }
                Activity::Commit(commit) => entries.push(Entry::Commit(commit.clone())),
                Activity::Change(change) => entries.push(Entry::Change(change.clone())),
                Activity::Review(review) => {
                    let threads: Vec<Thread> = details
                        .threads
                        .iter()
                        .filter(|thread| thread.review.as_deref() == Some(review.id.as_str()))
                        .cloned()
                        .collect();
                    placed.push(&review.id);
                    let quiet = review.body.trim().is_empty() && threads.is_empty();
                    match (quiet, review.state) {
                        (true, ReviewState::Commented | ReviewState::Pending) => {}
                        (true, state) => entries.push(Entry::Verdict {
                            author: review.author.clone(),
                            state,
                            at: review.submitted,
                        }),
                        (false, state) => {
                            entries.push(Entry::Post(Post {
                                author: review.author.clone(),
                                did: reviewed(state),
                                at: review.submitted,
                                state: Some(state),
                                body: review.body.clone(),
                                tags: Vec::new(),
                            }));
                            entries.extend(threads.into_iter().map(Entry::Thread));
                        }
                    }
                }
            }
        }
        for thread in &details.threads {
            let known = thread.review.as_deref().is_some_and(|review| placed.contains(&review));
            if let (false, Some(first)) = (known, thread.comments.first()) {
                entries.push(Entry::Post(Post {
                    author: first.author.clone(),
                    did: reviewed(ReviewState::Commented),
                    at: Some(first.created),
                    state: Some(ReviewState::Commented),
                    body: String::new(),
                    tags: Vec::new(),
                }));
                entries.push(Entry::Thread(thread.clone()));
            }
        }
        entries.push(Entry::Merge);

        entries
    }

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn muted(&self) -> Style {
        Self::ink(self.colors.tints.muted)
    }

    fn faint(&self) -> Style {
        Self::ink(self.colors.tints.gutter)
    }

    pub fn tab_at(&self, column: u16, row: u16) -> Option<Tab> {
        self.heading().tab_at(self.area, column, row)
    }

    pub fn reading(&self) -> Reading {
        Reading {
            viewer: self.viewer.clone(),
            now: self.now,
            colors: self.colors,
            syntax: self.syntax.clone(),
        }
    }

    pub fn label(&mut self, reply: String, resolve: String) {
        self.keys = (reply, resolve);
    }

    pub fn resolve(&mut self, id: &str, resolved: bool) {
        for thread in &mut self.details.threads {
            if thread.id == id {
                thread.resolved = resolved;
            }
        }
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if let Entry::Thread(thread) = entry
                && thread.id == id
            {
                thread.resolved = resolved;
                if let Some(folded) = self.folded.get_mut(index) {
                    *folded = resolved && self.resolved;
                }
            }
        }
        self.follow = true;
    }

    pub fn hover(&mut self, column: u16, row: u16) {
        self.hover = Some(Position::new(column, row));
    }

    pub fn click(&mut self, column: u16, row: u16) -> Option<Action> {
        self.hover(column, row);
        let (entry, action) = self.hovered().map(|button| (button.entry, button.action))?;
        self.cursor = entry;

        Some(action)
    }

    fn hovered(&self) -> Option<&Button> {
        let at = self.hover.filter(|at| self.main.contains(*at))?;
        let line = self.top + usize::from(at.y - self.main.y);
        let column = usize::from(at.x - self.main.x);

        self.buttons
            .iter()
            .find(|button| button.lines.contains(&line) && button.columns.contains(&column))
    }

    fn lit(&self, buffer: &mut Buffer) {
        let Some(button) = self.hovered() else {
            return;
        };
        let accent = Color::from(self.colors.accent);
        let style = match button.action {
            Action::Reply => Style::new().fg(accent),
            _ => Style::new().fg(Color::from(self.colors.tints.background)).bg(accent),
        };
        for line in button.lines.clone().filter(|line| *line >= self.top) {
            let y = usize::from(self.main.y) + line - self.top;
            for column in button.columns.clone() {
                let place = Position::new(
                    self.main.x.saturating_add(u16::try_from(column).unwrap_or(u16::MAX)),
                    u16::try_from(y).unwrap_or(u16::MAX),
                );
                if self.main.contains(place) {
                    buffer[place].set_style(style);
                }
            }
        }
    }

    pub fn thread(&self) -> Option<&Thread> {
        match self.entries.get(self.cursor)? {
            Entry::Thread(thread) => Some(thread),
            _ => None,
        }
    }

    pub fn replying(&self) -> Option<Subject> {
        let thread = self.thread()?;
        let author = match thread.comments.first() {
            Some(first) if Some(&first.author) == self.viewer.as_ref() => YOURSELF.to_owned(),
            Some(first) => first.author.clone(),
            None => String::new(),
        };

        Some(Subject::Thread { id: thread.id.clone(), author })
    }

    pub fn pending(&self) -> Option<&str> {
        self.details.pending.as_deref()
    }

    pub fn pending_comments(&self) -> usize {
        waiting(&self.details.threads)
    }

    pub fn deletable(&self) -> Option<&str> {
        mine(self.thread()?, self.viewer.as_deref())
    }

    pub fn holding(&self) -> Vec<&'static str> {
        if self.thread().is_some() { vec![page::THREAD] } else { Vec::new() }
    }

    pub fn threads(&self) -> &[Thread] {
        &self.details.threads
    }

    pub fn waiting(&self) -> bool {
        self.progress == Progress::Loading
    }

    fn person(&self, login: &str) -> Style {
        Self::ink(self.colors.person(&self.name(login))).add_modifier(Modifier::BOLD)
    }

    fn pill(&self, words: &str, color: Rgb) -> Vec<Span<'static>> {
        let pill = Pill::of(color, self.colors.tints.background);
        vec![
            Span::styled(icon::CAP_LEFT, Self::ink(pill.ground)),
            Span::styled(words.to_owned(), Self::ink(pill.ink).bg(Color::from(pill.ground))),
            Span::styled(icon::CAP_RIGHT, Self::ink(pill.ground)),
        ]
    }

    fn shimmer(&self, x: usize, y: usize) -> Style {
        let across = i64::try_from(x + y).unwrap_or(0);
        let span = 160 + 2 * GLOW;
        let lit = self.now.as_millisecond().rem_euclid(SWEEP) * span * 1_000 / SWEEP - GLOW * 1_000;
        let reach = GLOW * 1_000;
        let glow = (reach - (across * 1_000 - lit).abs()).max(0);
        let mix = FAINTEST + (STRONGEST - FAINTEST) * glow * glow / (reach * reach);
        let mix = u8::try_from(mix).expect("a mix between two bytes is a byte");

        Self::ink(self.colors.tints.background.blend(self.colors.tints.foreground, mix))
    }

    fn name(&self, login: &str) -> String {
        if self.viewer.as_deref() == Some(login) { "you".to_owned() } else { login.to_owned() }
    }

    fn age(&self, at: Option<Timestamp>) -> String {
        at.map_or_else(String::new, |at| ago(at, self.now))
    }

    fn state(&self) -> (&'static str, &'static str, Rgb) {
        match self.pull_request.state {
            State::Open => (icon::OPEN, "Open", self.colors.tints.added_text),
            State::Draft => (icon::DRAFT, "Draft", self.colors.tints.muted),
            State::Merged => (icon::MERGED, "Merged", self.colors.merged),
            State::Closed => (icon::CLOSED, "Closed", self.colors.tints.removed_text),
        }
    }

    fn checked(&self, state: CheckState) -> (&'static str, Rgb) {
        match state {
            CheckState::Passed => (icon::PASSED, self.colors.tints.added_text),
            CheckState::Failed => (icon::FAILED, self.colors.tints.removed_text),
            CheckState::Pending | CheckState::Running => {
                (icon::RUNNING, self.colors.tints.attention)
            }
            CheckState::Cancelled => (icon::CANCELLED, self.colors.tints.muted),
            CheckState::Skipped => (icon::SKIPPED, self.colors.tints.muted),
        }
    }

    fn opinion(&self, state: Option<ReviewState>) -> (&'static str, Rgb) {
        match state {
            Some(ReviewState::Approved) => (icon::APPROVED, self.colors.tints.added_text),
            Some(ReviewState::ChangesRequested) => {
                (icon::CHANGES_REQUESTED, self.colors.tints.removed_text)
            }
            Some(ReviewState::Commented | ReviewState::Dismissed | ReviewState::Pending) => {
                (icon::COMMENT, self.colors.tints.muted)
            }
            None => (icon::REVIEW_REQUIRED, self.colors.tints.attention),
        }
    }

    pub fn heading(&self) -> Heading {
        let loaded = self.progress == Progress::Loaded;

        Heading {
            repository: self.repository.clone(),
            pull_request: self.pull_request.clone(),
            viewer: self.viewer.clone(),
            commits: loaded.then(|| {
                self.entries.iter().filter(|entry| matches!(entry, Entry::Commit(_))).count()
            }),
            checks: loaded.then_some(self.details.checks.len()),
            colors: self.colors,
        }
    }

    fn timeline(&self, width: usize) -> (Vec<Line<'static>>, Vec<usize>, Vec<Button>) {
        let mut lines = Vec::new();
        let mut starts = Vec::new();
        let mut buttons = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 && !matches!(entry, Entry::Thread(_)) {
                lines.push(Line::from(Span::styled("│", self.faint())));
            }
            starts.push(lines.len());
            let selected = index == self.cursor;
            let folded = self.folded.get(index).copied().unwrap_or(false);
            match entry {
                Entry::Post(post) if post.state.is_some() => {
                    lines.extend(self.shut(self.review(post, selected, width), folded, width, 1));
                }
                Entry::Post(post) => {
                    lines.extend(self.shut(self.post(post, selected, width), folded, width, 3));
                }
                Entry::Thread(thread) => {
                    let drawn = self.thread_box(thread, selected, folded, width);
                    let end = lines.len() + drawn.len();
                    if drawn.len() > 6 {
                        let inside = 2 * RAILED;
                        let room = width.saturating_sub(inside + RAILED);
                        buttons.push(Button {
                            entry: index,
                            lines: end - 6..end - 3,
                            columns: inside..inside + room,
                            action: Action::Reply,
                        });
                        buttons.push(Button {
                            entry: index,
                            lines: end - 2..end - 1,
                            columns: inside..inside + pressing(thread).len(),
                            action: Action::Resolve,
                        });
                    }
                    lines.extend(drawn);
                }
                Entry::Verdict { author, state, at } => {
                    let (glyph, color) = self.opinion(Some(*state));
                    let words = format!(" {}  ·  {}", reviewed(*state), self.age(*at));
                    lines.push(self.event(glyph, color, author, &words, selected));
                }
                Entry::Commit(commit) => lines.push(self.commit(commit, selected, width)),
                Entry::Change(change) => {
                    let (glyph, color, words) = self.changed(change);
                    let words = format!(" {words}  ·  {}", ago(change.at, self.now));
                    lines.push(self.event(glyph, color, &change.actor, &words, selected));
                }
                Entry::Merge => {
                    lines.extend(self.shut(self.merge(selected, width), folded, width, 1));
                }
            }
        }

        (lines, starts, buttons)
    }

    fn markdown(&self, text: &str, width: usize) -> Vec<Line<'static>> {
        match self.written.get(&(hashed(text), width)) {
            Some(lines) => lines.clone(),
            None => Markdown { colors: self.colors, syntax: &self.syntax }.lines(text, width),
        }
    }

    fn write(&mut self, width: usize) {
        let room = Frame { width, edge: Style::new() }.room();
        let nested = room.saturating_sub(RAILED);
        let said = nested.saturating_sub(RAILED);
        if self.written.keys().any(|(_, drawn)| ![room, nested, said].contains(drawn)) {
            self.written.clear();
        }
        let mut wanted: Vec<(String, usize)> = Vec::new();
        for entry in &self.entries {
            match entry {
                Entry::Post(post) => {
                    let width = if post.state.is_some() { nested } else { room };
                    wanted.push((post.body.trim().to_owned(), width));
                }
                Entry::Thread(thread) => {
                    wanted.extend(
                        thread
                            .comments
                            .iter()
                            .map(|comment| (comment.body.trim().to_owned(), said)),
                    );
                    let key = quoting(thread);
                    if !self.quoted.contains_key(&key) {
                        let quote = self.quote(thread);
                        self.quoted.insert(key, quote);
                    }
                }
                _ => {}
            }
        }
        for (text, width) in wanted {
            let key = (hashed(&text), width);
            if !self.written.contains_key(&key) {
                let lines =
                    Markdown { colors: self.colors, syntax: &self.syntax }.lines(&text, width);
                self.written.insert(key, lines);
            }
        }
    }

    fn shut(
        &self,
        mut drawn: Vec<Line<'static>>,
        folded: bool,
        width: usize,
        kept: usize,
    ) -> Vec<Line<'static>> {
        if !folded || drawn.len() < kept + 2 {
            return drawn;
        }
        let boxed = drawn[0].spans.first().is_some_and(|span| span.content.starts_with('╭'));
        let bottom = if boxed { drawn.pop() } else { None };
        let hidden = drawn.len() - kept;
        let words = match hidden {
            1 => format!("{} 1 line folded", icon::SHUT),
            hidden => format!("{} {hidden} lines folded", icon::SHUT),
        };
        let words = Span::styled(words, self.muted());
        let edge = drawn[0].spans.first().map_or_else(Style::new, |span| span.style);
        drawn.truncate(kept);
        drawn.push(if boxed {
            Frame { width, edge }.row(vec![words])
        } else {
            Line::from(vec![Span::styled(RAIL, self.faint()), words])
        });
        drawn.extend(bottom);

        drawn
    }

    fn edge(&self, selected: bool) -> Style {
        if selected { Self::ink(self.colors.accent) } else { self.faint() }
    }

    fn event(
        &self,
        glyph: &'static str,
        color: Rgb,
        actor: &str,
        words: &str,
        selected: bool,
    ) -> Line<'static> {
        let words_style = if selected { Style::new() } else { self.muted() };

        Line::from(vec![
            Span::styled(format!("{glyph} "), Self::ink(color)),
            Span::styled(self.name(actor), self.person(actor)),
            Span::styled(words.to_owned(), words_style),
        ])
    }

    fn commit(&self, commit: &Commit, selected: bool, width: usize) -> Line<'static> {
        let hash: String = commit.id.chars().take(HASH).collect();
        let checked = commit.checks.map(|state| self.checked(state));
        let room = width.saturating_sub(2 + 2 + 2 + HASH);
        let headline = clipped(&commit.headline, room);
        let pad = room.saturating_sub(Span::raw(headline.as_str()).width());
        let headline_style =
            if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
        let (glyph, color) = checked.unwrap_or((" ", self.colors.tints.muted));

        Line::from(vec![
            Span::styled(format!("{} ", icon::COMMIT), self.edge(selected)),
            Span::styled(headline, headline_style),
            Span::raw(" ".repeat(pad + 1)),
            Span::styled(format!("{glyph} "), Self::ink(color)),
            Span::styled(hash, Self::ink(self.colors.accent)),
        ])
    }

    fn changed(&self, change: &Change) -> (&'static str, Rgb, String) {
        let muted = self.colors.tints.muted;
        match &change.kind {
            ChangeKind::Closed => {
                (icon::CLOSED, self.colors.tints.removed_text, "closed this".to_owned())
            }
            ChangeKind::Reopened => {
                (icon::OPEN, self.colors.tints.added_text, "reopened this".to_owned())
            }
            ChangeKind::Merged => (icon::MERGED, self.colors.merged, "merged this".to_owned()),
            ChangeKind::ReadyForReview => (
                icon::OPEN,
                self.colors.tints.added_text,
                "marked this ready for review".to_owned(),
            ),
            ChangeKind::ConvertedToDraft => {
                (icon::DRAFT, muted, "marked this as a draft".to_owned())
            }
            ChangeKind::ReviewRequested { reviewer } if reviewer.is_empty() => {
                (icon::REVIEW_REQUIRED, muted, "requested a review".to_owned())
            }
            ChangeKind::ReviewRequested { reviewer } => (
                icon::REVIEW_REQUIRED,
                muted,
                format!("requested a review from {}", self.name(reviewer)),
            ),
            ChangeKind::Retitled { from, to } => {
                (icon::EVENT, muted, format!("changed the title from “{from}” to “{to}”"))
            }
            ChangeKind::ForcePushed => (icon::PUSHED, muted, "force-pushed".to_owned()),
            ChangeKind::Other(words) => (icon::EVENT, muted, words.clone()),
        }
    }

    fn titled(&self, post: &Post) -> Vec<Span<'static>> {
        let mut title = vec![Span::styled(self.name(&post.author), self.person(&post.author))];
        let pill = match post.state {
            Some(ReviewState::Approved) => Some(("Approved", self.colors.tints.added_text)),
            Some(ReviewState::ChangesRequested) => {
                Some(("Changes requested", self.colors.tints.removed_text))
            }
            _ => None,
        };
        match pill {
            Some((words, color)) => {
                title.push(Span::raw(" "));
                title.extend(self.pill(words, color));
                title.push(Span::styled(format!(" {}", self.age(post.at)), self.muted()));
            }
            None => title
                .push(Span::styled(format!(" {} {}", post.did, self.age(post.at)), self.muted())),
        }

        title
    }

    fn tags(&self, words: &[&'static str]) -> Vec<Span<'static>> {
        let mut tags = Vec::new();
        for word in words {
            if !tags.is_empty() {
                tags.push(Span::raw(" "));
            }
            tags.extend(self.pill(word, self.colors.tints.muted));
        }

        tags
    }

    fn post(&self, post: &Post, selected: bool, width: usize) -> Vec<Line<'static>> {
        let frame = Frame { width, edge: self.edge(selected) };
        let mut lines =
            vec![frame.lid(), frame.split(self.titled(post), self.tags(&post.tags)), frame.rule()];
        let body = post.body.trim();
        for line in self.markdown(body, frame.room()) {
            lines.push(frame.row(line.spans));
        }
        if body.is_empty() {
            lines.push(frame.row(vec![Span::styled("No description provided.", self.muted())]));
        }
        lines.push(frame.bottom());

        lines
    }

    fn railed(&self, lines: Vec<Line<'static>>) -> impl Iterator<Item = Line<'static>> {
        let rail = Span::styled(RAIL, self.faint());

        lines.into_iter().map(move |line| {
            let mut spans = vec![rail.clone()];
            spans.extend(line.spans);
            Line::from(spans)
        })
    }

    fn review(&self, post: &Post, selected: bool, width: usize) -> Vec<Line<'static>> {
        let (glyph, color) = self.opinion(post.state);
        let mut title = vec![Span::styled(format!("{glyph} "), Self::ink(color))];
        title.extend(self.titled(post));
        let mut lines = vec![Line::from(title)];
        let body = post.body.trim();
        if body.is_empty() {
            return lines;
        }
        let frame = Frame { width: width.saturating_sub(RAILED), edge: self.edge(selected) };
        let mut boxed = vec![frame.lid()];
        boxed.extend(
            self.markdown(body, frame.room()).into_iter().map(|line| frame.row(line.spans)),
        );
        boxed.push(frame.bottom());
        lines.extend(self.railed(boxed));

        lines
    }

    fn thread_box(
        &self,
        thread: &Thread,
        selected: bool,
        folded: bool,
        width: usize,
    ) -> Vec<Line<'static>> {
        let frame = Frame { width: width.saturating_sub(RAILED), edge: self.edge(selected) };
        let shut = folded != (thread.resolved && !self.resolved);
        let chevron = format!("{} ", if shut { icon::SHUT } else { icon::OPEN_BELOW });
        let path = vec![
            Span::styled(chevron, self.muted()),
            Span::styled(thread.path.display().to_string(), Self::ink(self.colors.accent)),
        ];
        let mut notes = Vec::new();
        if matches!(thread.placement, Placement::Outdated { .. }) {
            notes.push("Outdated".to_owned());
        }
        if thread.resolved {
            notes.push("Resolved".to_owned());
        }
        if shut {
            notes.push(match thread.comments.len() {
                1 => "1 comment".to_owned(),
                comments => format!("{comments} comments"),
            });
        }
        let notes = vec![Span::styled(notes.join(" · "), self.muted())];
        if shut {
            return self.railed(vec![frame.shut(path, notes)]).collect();
        }

        let mut lines = vec![frame.lid(), frame.split(path, notes)];
        lines.extend(self.excerpt(thread, &frame));
        lines.push(frame.rule());
        lines.extend(self.said(thread, &frame));
        lines.push(frame.rule());
        let field = Frame { width: frame.room(), edge: self.faint() };
        let reply = vec![
            field.lid(),
            field.split(
                vec![Span::styled("Reply…", self.muted())],
                vec![Span::styled(self.keys.0.clone(), self.faint())],
            ),
            field.bottom(),
        ];
        lines.extend(reply.into_iter().map(|line| frame.row(line.spans)));
        lines.push(frame.rule());
        let button = pressing(thread);
        let pressed = Style::new()
            .fg(Color::from(self.colors.tints.foreground))
            .bg(Color::from(self.colors.tints.gutter));
        lines.push(frame.row(vec![
            Span::styled(button, pressed),
            Span::styled(format!("  {}", self.keys.1), self.faint()),
        ]));
        lines.push(frame.bottom());

        self.railed(lines).collect()
    }

    fn said(&self, thread: &Thread, frame: &Frame) -> Vec<Line<'static>> {
        let last = thread.comments.len().saturating_sub(1);
        let mut lines = Vec::new();
        for (index, comment) in thread.comments.iter().enumerate() {
            let mut heading = vec![
                Span::styled(self.name(&comment.author), self.person(&comment.author)),
                Span::styled(format!(" {}", ago(comment.created, self.now)), self.muted()),
            ];
            if comment.pending {
                heading.push(Span::styled(" pending", Self::ink(self.colors.tints.attention)));
            }
            let author = comment.author == self.pull_request.author;
            let tags = self.tags(&tagged(comment.role, author));
            lines.push(frame.split(heading, tags));
            let thread_line = if index < last { RAIL } else { "  " };
            let width = frame.room().saturating_sub(RAILED);
            for line in self.markdown(comment.body.trim(), width) {
                let mut spans = vec![Span::styled(thread_line, self.faint())];
                spans.extend(line.spans);
                lines.push(frame.row(spans));
            }
            if index < last {
                lines.push(frame.row(vec![Span::styled(RAIL, self.faint())]));
            }
        }

        lines
    }

    fn quote(&self, thread: &Thread) -> Vec<Line<'static>> {
        let numbered = numbered(&thread.excerpt);
        let shown = &numbered[numbered.len().saturating_sub(EXCERPT)..];
        let tab = " ".repeat(self.presentation.tab_width.max(1));
        let code: Vec<String> = shown
            .iter()
            .map(|(_, code)| code.chars().skip(1).collect::<String>().replace('\t', &tab))
            .collect();
        let source = Source::new(code.join("\n"));
        let highlighting = self.syntax.highlight(&source, &thread.path).ok();
        let plain = Self::ink(self.colors.tints.foreground);

        code.iter()
            .enumerate()
            .map(|(index, text)| {
                let mut spans = Vec::new();
                let mut at = 0;
                let coloured = highlighting.as_ref().map_or(&[][..], |found| found.line(index));
                for highlight in coloured {
                    let (start, end) = (highlight.span.start, highlight.span.end.min(text.len()));
                    let (Some(before), Some(inside)) = (text.get(at..start), text.get(start..end))
                    else {
                        continue;
                    };
                    spans.push(Span::styled(before.to_owned(), plain));
                    spans.push(Span::styled(inside.to_owned(), Self::ink(highlight.color)));
                    at = end;
                }
                spans.push(Span::styled(text.get(at..).unwrap_or_default().to_owned(), plain));

                Line::from(spans)
            })
            .collect()
    }

    fn excerpt(&self, thread: &Thread, frame: &Frame) -> Vec<Line<'static>> {
        let numbered = numbered(&thread.excerpt);
        let shown = &numbered[numbered.len().saturating_sub(EXCERPT)..];
        let quoted = match self.quoted.get(&quoting(thread)) {
            Some(quoted) => quoted.clone(),
            None => self.quote(thread),
        };
        let digits = shown
            .iter()
            .filter_map(|(number, _)| *number)
            .max()
            .map_or(0, |widest| widest.to_string().len());
        let inner = frame.width.saturating_sub(2);
        let tints = self.colors.tints;
        let look = self.presentation;

        shown
            .iter()
            .zip(quoted)
            .map(|((number, code), text)| {
                let (sign, tint, ink) = match code.chars().next() {
                    Some('+') => ("+", tints.added, tints.added_text),
                    Some('-') => ("-", tints.removed, tints.removed_text),
                    _ => (" ", tints.background, tints.added_text),
                };
                let changed = sign != " ";
                let tint = Color::from(if look.backgrounds { tint } else { tints.background });
                let mut spans = Vec::new();
                if look.line_numbers {
                    let number = number.map_or_else(String::new, |number| number.to_string());
                    spans.push(Span::styled(
                        format!(" {number:>digits$} "),
                        Self::ink(tints.gutter).bg(tint),
                    ));
                }
                let marker = match look.indicators {
                    Indicators::None => "",
                    Indicators::Bars if changed => "▎",
                    Indicators::Signs if changed => sign,
                    Indicators::Bars | Indicators::Signs => " ",
                };
                spans.push(Span::styled(marker, Self::ink(ink).bg(tint)));
                let used: usize = spans.iter().map(Span::width).sum();
                let mut room = inner.saturating_sub(used);
                for span in text.spans {
                    if room == 0 {
                        break;
                    }
                    let cut = clipped(&span.content, room);
                    room = room.saturating_sub(Span::raw(cut.as_str()).width());
                    spans.push(Span::styled(cut, span.style.bg(tint)));
                }
                spans.push(Span::styled(" ".repeat(room), Style::new().bg(tint)));

                frame.flush(spans)
            })
            .collect()
    }

    fn verdict_of_checks(&self) -> Rgb {
        let has = |wanted: &[CheckState]| {
            self.details.checks.iter().any(|check| wanted.contains(&check.state))
        };
        if has(&[CheckState::Failed, CheckState::Cancelled]) {
            self.colors.tints.removed_text
        } else if has(&[CheckState::Pending, CheckState::Running]) {
            self.colors.tints.attention
        } else {
            self.colors.tints.added_text
        }
    }

    fn verdict(&self) -> Rgb {
        let tints = self.colors.tints;
        let standing = self.pull_request.standing.as_ref();
        let failing = self
            .details
            .checks
            .iter()
            .any(|check| matches!(check.state, CheckState::Failed | CheckState::Cancelled));
        let running = self
            .details
            .checks
            .iter()
            .any(|check| matches!(check.state, CheckState::Pending | CheckState::Running));
        let decision = standing.and_then(|standing| standing.review_decision);
        let conflicting =
            standing.is_some_and(|standing| standing.mergeability == Mergeability::Conflicting);
        match self.pull_request.state {
            State::Merged => self.colors.merged,
            State::Closed => tints.removed_text,
            State::Draft => tints.muted,
            State::Open if failing || conflicting => tints.removed_text,
            State::Open if decision == Some(ReviewDecision::ChangesRequested) => tints.removed_text,
            State::Open if running || decision == Some(ReviewDecision::ReviewRequired) => {
                tints.attention
            }
            State::Open => tints.added_text,
        }
    }

    fn merge(&self, selected: bool, width: usize) -> Vec<Line<'static>> {
        let (glyph, word, color) = self.state();
        let verdict = self.verdict();
        let edge = if selected { self.edge(true) } else { Self::ink(verdict) };
        let frame = Frame { width, edge };
        let title = vec![
            Span::styled(format!("{glyph} "), Self::ink(color)),
            Span::styled("Merge", Self::ink(verdict).add_modifier(Modifier::BOLD)),
        ];
        let mut lines = vec![frame.top(title, Vec::new())];
        let good = self.colors.tints.added_text;
        let bad = self.colors.tints.removed_text;
        let waiting = self.colors.tints.attention;
        let mut say = |glyph: &'static str, color: Rgb, words: String, detail: String| {
            lines.push(frame.row(vec![
                Span::styled(format!("{glyph} "), Self::ink(color)),
                Span::raw(words),
                Span::styled(format!("   {detail}"), self.muted()),
            ]));
        };

        if !matches!(self.pull_request.state, State::Open | State::Draft) {
            say(
                glyph,
                color,
                format!("This pull request is {}", word.to_lowercase()),
                String::new(),
            );
            lines.push(frame.bottom());
            return lines;
        }
        if self.pull_request.state == State::Draft {
            say(
                icon::DRAFT,
                self.colors.tints.muted,
                "This is still a draft".to_owned(),
                String::new(),
            );
        }

        let standing = self.pull_request.standing.as_ref();
        match standing.and_then(|standing| standing.review_decision) {
            Some(ReviewDecision::Approved) => {
                say(icon::APPROVED, good, "Changes approved".to_owned(), String::new());
            }
            Some(ReviewDecision::ChangesRequested) => {
                say(icon::CHANGES_REQUESTED, bad, "Changes requested".to_owned(), String::new());
            }
            Some(ReviewDecision::ReviewRequired) => {
                say(icon::REVIEW_REQUIRED, waiting, "Review required".to_owned(), String::new());
            }
            None => {}
        }

        let count = |wanted: &[CheckState]| {
            self.details.checks.iter().filter(|check| wanted.contains(&check.state)).count()
        };
        let failing = count(&[CheckState::Failed, CheckState::Cancelled]);
        let running = count(&[CheckState::Pending, CheckState::Running]);
        let passing = count(&[CheckState::Passed]);
        if !self.details.checks.is_empty() {
            let tally = [(failing, "failing"), (running, "in progress"), (passing, "successful")]
                .into_iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, word)| format!("{count} {word}"))
                .collect::<Vec<_>>()
                .join(", ");
            if failing > 0 {
                say(icon::FAILED, bad, "Some checks were not successful".to_owned(), tally);
            } else if running > 0 {
                say(icon::RUNNING, waiting, "Some checks haven't completed yet".to_owned(), tally);
            } else {
                say(icon::PASSED, good, "All checks have passed".to_owned(), tally);
            }
        }

        match standing.map(|standing| standing.mergeability) {
            Some(Mergeability::Clean) => {
                say(
                    icon::PASSED,
                    good,
                    "No conflicts with the base branch".to_owned(),
                    String::new(),
                );
            }
            Some(Mergeability::Conflicting) => {
                let words = "This branch has conflicts that must be resolved".to_owned();
                say(icon::FAILED, bad, words, String::new());
            }
            Some(Mergeability::Unknown) | None => {}
        }
        if lines.len() == 1 {
            lines.push(frame.row(vec![Span::styled("Nothing known yet.", self.muted())]));
        }
        lines.push(frame.bottom());

        lines
    }

    fn sidebar(&self, area: Rect, buffer: &mut Buffer) {
        let heading = Style::new().add_modifier(Modifier::BOLD);
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut section = |title: &'static str, rows: Vec<Line<'static>>| {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::from(Span::styled(title, heading)));
            if rows.is_empty() {
                lines.push(Line::from(Span::styled("  none yet", self.faint())));
            }
            lines.extend(rows);
        };

        let reviewers = self.details.reviewers.iter().map(|reviewer| {
            let (glyph, color) = self.opinion(reviewer.state);
            Line::from(vec![
                Span::styled(format!("  {glyph} "), Self::ink(color)),
                Span::raw(self.name(&reviewer.login)),
            ])
        });
        section("Reviewers", reviewers.collect());

        let assignees = self.details.assignees.iter().map(|assignee| {
            Line::from(vec![
                Span::styled(format!("  {} ", icon::PERSON), self.muted()),
                Span::raw(self.name(assignee)),
            ])
        });
        section("Assignees", assignees.collect());

        let labels = self.pull_request.labels.iter().map(|label| {
            let pill = Pill::of(label.color, self.colors.tints.background);
            Line::from(vec![
                Span::raw("  "),
                Span::styled(icon::CAP_LEFT, Self::ink(pill.ground)),
                Span::styled(label.name.clone(), Self::ink(pill.ink).bg(Color::from(pill.ground))),
                Span::styled(icon::CAP_RIGHT, Self::ink(pill.ground)),
            ])
        });
        section("Labels", labels.collect());

        let urgency = |state: CheckState| match state {
            CheckState::Failed => 0,
            CheckState::Cancelled => 1,
            CheckState::Running => 2,
            CheckState::Pending => 3,
            CheckState::Passed => 4,
            CheckState::Skipped => 5,
        };
        let mut ordered: Vec<&Check> = self.details.checks.iter().collect();
        ordered.sort_by_key(|check| urgency(check.state));
        let passed = ordered.iter().filter(|check| check.state == CheckState::Passed).count();
        let mut checks: Vec<Line<'static>> = Vec::new();
        if !ordered.is_empty() {
            let cells = 10;
            let lit = (passed * cells).div_ceil(ordered.len()).min(cells);
            let colour = self.verdict_of_checks();
            checks.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(icon::CHANGE.repeat(lit), Self::ink(colour)),
                Span::styled(icon::CHANGE.repeat(cells - lit), self.faint()),
                Span::styled(format!("  {passed}/{}", ordered.len()), self.muted()),
            ]));
        }
        checks.extend(ordered.iter().take(MOST_CHECKS).map(|check| {
            let (glyph, color) = self.checked(check.state);
            let room = usize::from(area.width.saturating_sub(4));
            Line::from(vec![
                Span::styled(format!("  {glyph} "), Self::ink(color)),
                Span::raw(clipped(&check.name, room)),
            ])
        }));
        if ordered.len() > MOST_CHECKS {
            let more = format!("  +{} more", ordered.len() - MOST_CHECKS);
            checks.push(Line::from(Span::styled(more, self.muted())));
        }
        section("Checks", checks);

        let room = usize::from(area.width.saturating_sub(2));
        let people: Vec<String> =
            self.details.participants.iter().map(|login| self.name(login)).collect();
        let participants = wrapped(&people.join("  "), room)
            .into_iter()
            .map(|row| Line::from(Span::raw(format!("  {row}"))));
        section("Participants", participants.collect());

        for (line, y) in lines.iter().zip(area.y..area.bottom()) {
            buffer.set_line(area.x, y, line, area.width);
        }
    }

    fn say(&self, glyph: &str, words: &str, color: Rgb, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let line = Line::from(vec![
            Span::styled(format!("{glyph} "), Self::ink(color)),
            Span::styled(words.to_owned(), self.muted()),
        ]);
        buffer.set_line(area.x, area.y + 1.min(area.height - 1), &line, area.width);
    }

    fn skeleton(&self, area: Rect, buffer: &mut Buffer) {
        let frame = Frame { width: usize::from(area.width), edge: self.faint() };
        let bar = |length: usize, row: usize| -> Vec<Span<'static>> {
            (0..length.min(frame.room()))
                .map(|column| Span::styled("▅", self.shimmer(column, row)))
                .collect()
        };
        let lines = [
            frame.top(bar(24, 0), Vec::new()),
            frame.row(bar(58, 1)),
            frame.row(bar(44, 2)),
            frame.row(bar(52, 3)),
            frame.bottom(),
            Line::from(Span::styled("│", self.faint())),
            Line::from(bar(46, 6)),
            Line::from(Span::styled("│", self.faint())),
            frame.top(bar(18, 8), Vec::new()),
            frame.row(bar(40, 9)),
            frame.bottom(),
        ];
        for (line, y) in lines.iter().zip(area.y..area.bottom()) {
            buffer.set_line(area.x, y, line, area.width);
        }
    }

    fn scrollbar(&self, area: Rect, buffer: &mut Buffer) {
        if self.drawn <= self.height || area.is_empty() {
            return;
        }
        let track = usize::from(area.height);
        let thumb = (track * self.height / self.drawn).max(1);
        let start = (track - thumb) * self.top / (self.drawn - self.height).max(1);
        for row in start..(start + thumb).min(track) {
            let y = area.y + u16::try_from(row).expect("a row of the track fits the screen");
            buffer[(area.right() - 1, y)].set_symbol(icon::THUMB).set_style(self.faint());
        }
    }
}

impl Widget for &mut Conversation {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let base = Style::new()
            .bg(Color::from(self.colors.tints.background))
            .fg(Color::from(self.colors.tints.foreground));
        buffer.set_style(area, base);
        self.area = area;
        self.heading().draw(Tab::Conversation, area, buffer);

        let body = Rect {
            x: area.x + MARGIN,
            y: area.y + (Heading::TALL + 1).min(area.height),
            width: area.width.saturating_sub(2 * MARGIN),
            height: area.height.saturating_sub(Heading::TALL + 1),
        };
        if body.width < NARROWEST || body.height == 0 {
            return;
        }
        let beside = area.width >= NARROWEST_WITH_SIDEBAR;
        let main = Rect {
            width: if beside { body.width - SIDEBAR - 2 } else { body.width }.min(WIDEST),
            ..body
        };
        self.height = usize::from(main.height);

        match self.progress.clone() {
            Progress::Loading => {
                self.skeleton(main, buffer);
                return;
            }
            Progress::Failed(reason) => {
                self.say(icon::TROUBLE, &reason, self.colors.tints.removed_text, main, buffer);
                return;
            }
            Progress::Loaded => {}
        }

        self.write(usize::from(main.width));
        let (lines, starts, buttons) = self.timeline(usize::from(main.width));
        self.starts = starts;
        self.buttons = buttons;
        self.main = main;
        self.drawn = lines.len();
        if self.follow {
            let (start, end) = self.span(self.cursor);
            if start < self.top || end - start >= self.height {
                self.top = start;
            } else if end >= self.top + self.height {
                self.top = end + 1 - self.height;
            }
            self.follow = false;
        }
        self.top = self.top.min(self.drawn.saturating_sub(1));
        for (line, y) in lines.iter().skip(self.top).zip(main.y..main.bottom()) {
            buffer.set_line(main.x, y, line, main.width);
        }
        self.lit(buffer);
        self.scrollbar(Rect { x: main.right(), width: 1, ..main }, buffer);

        if beside {
            let sidebar = Rect { x: main.right() + 2, width: SIDEBAR, ..body };
            let sidebar = sidebar.intersection(area);
            self.sidebar(sidebar, buffer);
        }
    }
}

/// The box something said is drawn in: how wide it is and the colour of its
/// edge.
struct Frame {
    width: usize,
    edge: Style,
}

impl Frame {
    fn room(&self) -> usize {
        self.width.saturating_sub(4)
    }

    fn ruled(
        &self,
        ends: (&'static str, &'static str),
        left: Vec<Span<'static>>,
        right: Vec<Span<'static>>,
    ) -> Line<'static> {
        let wide = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
        let (left_wide, right_wide) = (wide(&left), wide(&right));
        let padding = if right_wide == 0 { 0 } else { 2 };
        let used = 3 + left_wide + 1 + right_wide + padding + 2;
        let rule = self.width.saturating_sub(used);
        let mut spans = vec![Span::styled(format!("{}─ ", ends.0), self.edge)];
        spans.extend(left);
        spans.push(Span::styled(format!(" {}", "─".repeat(rule)), self.edge));
        if right_wide > 0 {
            spans.push(Span::raw(" "));
            spans.extend(right);
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(format!("─{}", ends.1), self.edge));

        Line::from(spans)
    }

    fn top(&self, left: Vec<Span<'static>>, right: Vec<Span<'static>>) -> Line<'static> {
        self.ruled(("╭", "╮"), left, right)
    }

    fn row(&self, content: Vec<Span<'static>>) -> Line<'static> {
        let wide: usize = content.iter().map(Span::width).sum();
        let pad = self.room().saturating_sub(wide);
        let mut spans = vec![Span::styled("│", self.edge), Span::raw(" ")];
        spans.extend(content);
        spans.push(Span::raw(" ".repeat(pad + 1)));
        spans.push(Span::styled("│", self.edge));

        Line::from(spans)
    }

    fn flush(&self, content: Vec<Span<'static>>) -> Line<'static> {
        let wide: usize = content.iter().map(Span::width).sum();
        let mut spans = vec![Span::styled("│", self.edge)];
        spans.extend(content);
        spans.push(Span::raw(" ".repeat(self.width.saturating_sub(2 + wide))));
        spans.push(Span::styled("│", self.edge));

        Line::from(spans)
    }

    fn split(&self, left: Vec<Span<'static>>, right: Vec<Span<'static>>) -> Line<'static> {
        let wide = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
        let gap = self.room().saturating_sub(wide(&left) + wide(&right));
        let mut content = left;
        content.push(Span::raw(" ".repeat(gap)));
        content.extend(right);

        self.row(content)
    }

    fn rule(&self) -> Line<'static> {
        let rule = "─".repeat(self.width.saturating_sub(2));

        Line::from(Span::styled(format!("├{rule}┤"), self.edge))
    }

    fn lid(&self) -> Line<'static> {
        let rule = "─".repeat(self.width.saturating_sub(2));

        Line::from(Span::styled(format!("╭{rule}╮"), self.edge))
    }

    fn shut(&self, left: Vec<Span<'static>>, right: Vec<Span<'static>>) -> Line<'static> {
        self.ruled(("╶", "╴"), left, right)
    }

    fn bottom(&self) -> Line<'static> {
        let rule = "─".repeat(self.width.saturating_sub(2));

        Line::from(Span::styled(format!("╰{rule}╯"), self.edge))
    }
}

fn quoting(thread: &Thread) -> u64 {
    hashed(&format!("{}\n{}", thread.path.display(), thread.excerpt))
}

fn numbered(hunk: &str) -> Vec<(Option<usize>, &str)> {
    let mut lines = hunk.lines();
    let header = lines.next().filter(|header| header.starts_with("@@")).unwrap_or_default();
    let start = |sign: char| {
        let range = header.split_whitespace().find_map(|word| word.strip_prefix(sign))?;

        range.split(',').next()?.parse::<usize>().ok()
    };
    let (mut old, mut new) = (start('-'), start('+'));
    let step = |number: &mut Option<usize>| {
        let at = *number;
        *number = at.map(|at| at + 1);
        at
    };

    lines
        .filter(|code| !code.starts_with("@@"))
        .map(|code| match code.chars().next() {
            Some('+') => (step(&mut new), code),
            Some('-') => (step(&mut old), code),
            Some('\\') => (None, code),
            _ => {
                step(&mut old);
                (step(&mut new), code)
            }
        })
        .collect()
}

fn hashed(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);

    hasher.finish()
}

fn pressing(thread: &Thread) -> &'static str {
    if thread.resolved { " Unresolve conversation " } else { " Resolve conversation " }
}

pub fn waiting(threads: &[Thread]) -> usize {
    threads.iter().flat_map(|thread| &thread.comments).filter(|comment| comment.pending).count()
}

pub fn mine<'thread>(thread: &'thread Thread, viewer: Option<&str>) -> Option<&'thread str> {
    let pending = |comment: &&crate::model::Comment| {
        comment.pending && Some(comment.author.as_str()) == viewer
    };

    thread.comments.iter().rev().find(pending).map(|comment| comment.id.as_str())
}

fn tagged(role: Role, author: bool) -> Vec<&'static str> {
    let role = match role {
        Role::Owner => Some("Owner"),
        Role::Member => Some("Member"),
        Role::Collaborator => Some("Collaborator"),
        Role::Contributor => Some("Contributor"),
        Role::None => None,
    };

    role.into_iter().chain(author.then_some("Author")).collect()
}

fn reviewed(state: ReviewState) -> &'static str {
    match state {
        ReviewState::Approved => "approved these changes",
        ReviewState::ChangesRequested => "requested changes",
        ReviewState::Dismissed => "had their review dismissed",
        ReviewState::Commented | ReviewState::Pending => "reviewed",
    }
}

fn clipped(text: &str, room: usize) -> String {
    if Span::raw(text).width() <= room {
        return text.to_owned();
    }
    let mut kept = String::new();
    for character in text.chars() {
        kept.push(character);
        if Span::raw(kept.as_str()).width() + 1 > room {
            kept.pop();
            break;
        }
    }
    kept.push('…');

    kept
}

fn wrapped(text: &str, room: usize) -> Vec<String> {
    if text.is_empty() || room == 0 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for paragraph in text.lines() {
        let paragraph = paragraph.replace('\t', TAB);
        let indent: String = paragraph.chars().take_while(|character| *character == ' ').collect();
        let indent = if indent.len() >= room { String::new() } else { indent };
        let mut row = indent.clone();
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let fits = Span::raw(row.as_str()).width() + 1 + Span::raw(word).width() <= room;
            if row.trim().is_empty() {
                row.push_str(word);
            } else if fits {
                row.push(' ');
                row.push_str(word);
            } else {
                rows.push(std::mem::replace(&mut row, format!("{indent}{word}")));
            }
            while Span::raw(row.as_str()).width() > room {
                let mut head = String::new();
                let mut rest = String::new();
                for character in row.chars() {
                    if rest.is_empty() && Span::raw(head.as_str()).width() < room {
                        head.push(character);
                    } else {
                        rest.push(character);
                    }
                }
                rows.push(head);
                row = rest;
            }
        }
        rows.push(row);
    }

    rows
}
