//! A pull request's checks: every job CI ran, and beside them the steps and log of the one under the cursor.

use std::collections::{BTreeMap, BTreeSet};

use hue::Rgb;
use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use crate::forge::{Feature, Features};
use crate::log::{self, Entry, Level, Paint};
use crate::model::{Artifact, Check, CheckState, Run, Severity, Step};
use crate::page::Action;
use crate::ui::{Heading, Tab, ago, icon};

const MARGIN: u16 = 2;
const WIDE: u16 = 96;
const NARROWEST: u16 = 36;
const WIDEST: u16 = 52;
const SUMMARY: u16 = 3;
const MANY: usize = 12;
const CURSOR: &str = "▌";
const BAR: &str = "━";
const RULE: &str = "│";
const UNGROUPED: &str = "Other checks";
const BACK: &str = "‹ All checks";
const WHEEL: usize = 3;
const WRAPPED: usize = 8;
const INSET: u16 = 3;
const BETWEEN: u16 = 2;
const KILO: u64 = 1024;
const MEGA: u64 = KILO * KILO;
const GIGA: u64 = MEGA * KILO;
const STATES: [CheckState; 6] = [
    CheckState::Failed,
    CheckState::Cancelled,
    CheckState::Running,
    CheckState::Pending,
    CheckState::Skipped,
    CheckState::Passed,
];

/// What Glean holds of one job's log: asked for, read and cut into steps, or refused.
#[derive(Clone, Debug)]
enum Held {
    Asked,
    Read(Vec<Vec<Entry>>),
    Refused(String),
}

/// What Glean holds of one run's artifacts: asked for, listed, or refused.
#[derive(Clone, Debug)]
enum Kept {
    Asked,
    Listed(Vec<Artifact>),
    Refused(String),
}

/// What Enter or a click asks the rest of Glean for: a job's log, or a run
/// started again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Log(String),
    Rerun { run: String, failed: bool },
}

/// A row of the list: a workflow's name, or one of the checks under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Group(usize),
    Summary(usize),
    Check(usize),
}

/// What a row beside the list stands for, so Enter knows what to do there.
/// The cursor stops on every row but the still ones and the ones that carry
/// on the row above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Still,
    More,
    Noted(usize),
    Back,
    Step(usize),
    Group(usize, usize),
    Printed,
    Buttons,
    Job(usize),
    Matrix(usize),
    File(usize),
}

/// The checks of a pull request under its heading: the list of them grouped by
/// workflow, and the steps and log of the one under the cursor.
#[derive(Clone, Debug)]
pub struct Checks {
    heading: Heading,
    features: Features,
    kept: BTreeMap<String, Kept>,
    spread: BTreeSet<String>,
    ran: Vec<Check>,
    groups: Vec<(String, Vec<usize>)>,
    folded: BTreeSet<String>,
    settled: bool,
    cursor: usize,
    top: usize,
    reading: bool,
    seeking: bool,
    held: BTreeMap<String, Held>,
    steps: BTreeSet<usize>,
    unfolded: BTreeSet<(usize, usize)>,
    line: usize,
    scroll: usize,
    now: Timestamp,
    area: Rect,
    list: Rect,
    detail: Rect,
    parts: Vec<Part>,
    printed: Vec<String>,
    buttons: Vec<(Rect, bool)>,
    pointer: Option<Position>,
}

impl Checks {
    pub fn new(heading: Heading, features: Features) -> Self {
        Self {
            heading,
            features,
            kept: BTreeMap::new(),
            spread: BTreeSet::new(),
            ran: Vec::new(),
            groups: Vec::new(),
            folded: BTreeSet::new(),
            settled: false,
            cursor: 0,
            top: 0,
            reading: false,
            seeking: false,
            held: BTreeMap::new(),
            steps: BTreeSet::new(),
            unfolded: BTreeSet::new(),
            line: 0,
            scroll: 0,
            now: Timestamp::now(),
            area: Rect::default(),
            list: Rect::default(),
            detail: Rect::default(),
            parts: Vec::new(),
            printed: Vec::new(),
            buttons: Vec::new(),
            pointer: None,
        }
    }

    pub fn list(&mut self, heading: Heading, checks: Vec<Check>) {
        let chosen = self.selected().map(|check| (labelled(check, &self.ran), check.name.clone()));
        let summarised = match self.rows().get(self.cursor) {
            Some(Row::Summary(group)) => self.groups.get(*group).map(|(name, _)| name.clone()),
            _ => None,
        };
        self.heading = heading;
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, check) in checks.iter().enumerate() {
            let name = labelled(check, &checks);
            match groups.iter_mut().find(|(group, _)| *group == name) {
                Some((_, members)) => members.push(index),
                None => groups.push((name, vec![index])),
            }
        }
        let worst = |members: &[usize]| members.iter().map(|index| checks[*index].state).max();
        for (_, members) in &mut groups {
            members.sort_by_key(|index| std::cmp::Reverse(checks[*index].state));
        }
        groups.sort_by_key(|(_, members)| std::cmp::Reverse(worst(members)));
        if !self.settled && !checks.is_empty() {
            self.settled = true;
            self.folded = groups
                .iter()
                .filter(|(_, members)| worst(members) <= Some(CheckState::Passed))
                .filter(|_| {
                    checks.len() > MANY && Check::rollup(&checks) > Some(CheckState::Passed)
                })
                .map(|(name, _)| name.clone())
                .collect();
        }
        self.ran = checks;
        self.groups = groups;
        let rows = self.rows();
        let kept = chosen.and_then(|(group, name)| {
            rows.iter().position(|row| match row {
                Row::Check(index) => {
                    labelled(&self.ran[*index], &self.ran) == group && self.ran[*index].name == name
                }
                Row::Group(_) | Row::Summary(_) => false,
            })
        });
        let kept = kept.or_else(|| {
            let name = summarised.as_ref()?;
            rows.iter().position(|row| match row {
                Row::Summary(index) => &self.groups[*index].0 == name,
                _ => false,
            })
        });
        let summary = rows.iter().position(|row| matches!(row, Row::Summary(_)));
        let first = summary.or(rows.iter().position(|row| matches!(row, Row::Check(_))));
        if let Some(row) = kept {
            self.cursor = row;
        } else {
            self.cursor = first.unwrap_or(0);
            self.reading = false;
            self.settle();
        }
    }

    pub fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    pub fn is_empty(&self) -> bool {
        self.ran.is_empty()
    }

    pub fn reading(&self) -> bool {
        self.reading
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (index, (name, members)) in self.groups.iter().enumerate() {
            rows.push(Row::Group(index));
            if !self.folded.contains(name) {
                if members.iter().any(|member| self.ran[*member].run.is_some()) {
                    rows.push(Row::Summary(index));
                }
                rows.extend(members.iter().map(|member| Row::Check(*member)));
            }
        }

        rows
    }

    pub fn selected(&self) -> Option<&Check> {
        match self.rows().get(self.cursor) {
            Some(Row::Check(index)) => self.ran.get(*index),
            _ => None,
        }
    }

    fn group(&self) -> Option<usize> {
        match self.rows().get(self.cursor) {
            Some(Row::Group(index) | Row::Summary(index)) => Some(*index),
            _ => None,
        }
    }

    fn within(&self) -> Option<usize> {
        match self.rows().get(self.cursor)? {
            Row::Group(index) | Row::Summary(index) => Some(*index),
            Row::Check(check) => {
                self.groups.iter().position(|(_, members)| members.contains(check))
            }
        }
    }

    fn flowing(&self, group: usize) -> Option<&Run> {
        let (_, members) = self.groups.get(group)?;

        members.iter().find_map(|index| self.ran[*index].run.as_ref())
    }

    /// The run the cursor is in, and whether any of its jobs failed, for
    /// asking to run it again.
    pub fn run_under_cursor(&self) -> Option<(String, bool)> {
        let group = self.within().filter(|_| self.features.has(Feature::Rerun))?;
        let run = self.flowing(group)?.id.clone();
        let failed = self.groups[group].1.iter().any(|index| {
            matches!(self.ran[*index].state, CheckState::Failed | CheckState::Cancelled)
        });

        Some((run, failed))
    }

    /// The run whose artifacts are now wanted, once for each run the cursor
    /// rests on.
    pub fn wanted(&mut self) -> Option<String> {
        let run = self.flowing(self.group()?)?.id.clone();
        if !self.features.has(Feature::Logs) || self.kept.contains_key(&run) {
            return None;
        }
        self.kept.insert(run.clone(), Kept::Asked);

        Some(run)
    }

    pub fn collected(&mut self, run: &str, listed: Result<Vec<Artifact>, String>) {
        let kept = match listed {
            Ok(artifacts) => Kept::Listed(artifacts),
            Err(reason) => Kept::Refused(reason),
        };
        self.kept.insert(run.to_owned(), kept);
    }

    /// Folds the workflow the cursor is in, or unfolds it, leaving the cursor
    /// on the workflow.
    pub fn fold(&mut self) {
        let Some(group) = self.within() else {
            return;
        };
        let name = self.groups[group].0.clone();
        if !self.folded.remove(&name) {
            self.folded.insert(name);
        }
        self.reading = false;
        let row = self.rows().iter().position(|row| *row == Row::Group(group));
        self.cursor = row.unwrap_or(0);
        self.settle();
    }

    fn read(&self) -> Option<&[Vec<Entry>]> {
        let job = self.selected()?.job.as_ref()?;
        match self.held.get(job)? {
            Held::Read(sections) => Some(sections),
            Held::Asked | Held::Refused(_) => None,
        }
    }

    fn settle(&mut self) {
        self.unfolded.clear();
        self.spread.clear();
        self.scroll = 0;
        self.steps = match (self.selected(), self.read()) {
            (Some(check), Some(sections)) if check.steps.is_empty() => {
                (0..sections.len()).collect()
            }
            (Some(check), Some(_)) => check
                .steps
                .iter()
                .enumerate()
                .filter(|(_, step)| step.state == CheckState::Failed)
                .map(|(index, _)| index)
                .collect(),
            _ => BTreeSet::new(),
        };
        self.line = 0;
        self.seeking = true;
    }

    fn seek(&mut self, lines: &[(Line<'static>, Level)], parts: &[Part]) {
        let failed = lines
            .iter()
            .zip(parts)
            .position(|((_, level), part)| *part == Part::Printed && *level == Level::Error);
        let first = parts.iter().position(|part| {
            !matches!(part, Part::Still | Part::More | Part::Buttons | Part::Back | Part::Noted(_))
        });
        self.line = failed.or(first).unwrap_or(0);
        self.seeking = false;
    }

    fn go(&mut self, row: usize) {
        let last = self.rows().len().saturating_sub(1);
        let row = row.min(last);
        if row != self.cursor {
            self.cursor = row;
            self.settle();
        }
    }

    pub fn run(&mut self, action: Action) {
        if self.reading {
            let page = usize::from(self.detail.height).max(1);
            let last = self.parts.len().saturating_sub(1);
            let stops = |part: &Part| !matches!(part, Part::Still | Part::More | Part::Buttons);
            let after = |line: usize| {
                let ahead = self.parts.iter().skip(line).position(stops).map(|found| line + found);
                ahead.or_else(|| self.parts.iter().rposition(stops))
            };
            let before = |line: usize| {
                let behind = self.parts.iter().take(line + 1).rposition(stops);
                behind.or_else(|| self.parts.iter().position(stops))
            };
            let landed = match action {
                Action::Next => after(self.line + 1),
                Action::Previous => before(self.line.saturating_sub(1)),
                Action::HalfPageDown => after((self.line + page.div_ceil(2)).min(last)),
                Action::HalfPageUp => before(self.line.saturating_sub(page.div_ceil(2))),
                Action::PageDown => after((self.line + page).min(last)),
                Action::PageUp => before(self.line.saturating_sub(page)),
                Action::Top => after(0),
                Action::Bottom => before(last),
                _ => None,
            };
            self.line = landed.unwrap_or(self.line);
            return;
        }
        let page = usize::from(self.list.height).max(1);
        let last = self.rows().len().saturating_sub(1);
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

    fn ask(&mut self, check: usize) -> Option<Wanted> {
        let job = self.ran[check].job.clone().filter(|_| self.features.has(Feature::Logs))?;
        if self.held.contains_key(&job) {
            return None;
        }
        self.held.insert(job.clone(), Held::Asked);

        Some(Wanted::Log(job))
    }

    fn jump(&mut self, check: usize) -> Option<Wanted> {
        if let Some((name, _)) = self.groups.iter().find(|(_, members)| members.contains(&check)) {
            self.folded.remove(&name.clone());
        }
        let row = self.rows().iter().position(|row| *row == Row::Check(check))?;
        self.cursor = row;
        self.reading = true;
        self.settle();

        self.ask(check)
    }

    /// Enter: steps into a workflow's summary or a check, or does what the row
    /// under the cursor beside the list is for. Returns what is now wanted
    /// from the forge.
    pub fn open(&mut self) -> Option<Wanted> {
        if self.reading {
            match self.parts.get(self.line).copied() {
                Some(Part::Step(step)) if !self.steps.remove(&step) => {
                    self.steps.insert(step);
                }
                Some(Part::Group(step, entry)) if !self.unfolded.remove(&(step, entry)) => {
                    self.unfolded.insert((step, entry));
                }
                Some(Part::Matrix(member)) => {
                    let base = matrix(&self.ran[member].name).unwrap_or_default().to_owned();
                    if !self.spread.remove(&base) {
                        self.spread.insert(base);
                    }
                }
                Some(Part::Job(check)) => return self.jump(check),
                Some(Part::Back) => self.reading = false,
                _ => {}
            }
            return None;
        }
        match self.rows().get(self.cursor).copied()? {
            Row::Group(_) => {
                self.fold();

                None
            }
            Row::Summary(_) => {
                self.reading = true;

                None
            }
            Row::Check(index) => {
                self.reading = true;

                self.ask(index)
            }
        }
    }

    /// Moves the cursor across from the list to the summary or the check
    /// beside it. Returns what is now wanted from the forge.
    pub fn across(&mut self) -> Option<Wanted> {
        if self.reading
            || self.group().is_some_and(|_| self.selected().is_none() && !self.summarising())
        {
            return None;
        }

        self.open()
    }

    fn summarising(&self) -> bool {
        matches!(self.rows().get(self.cursor), Some(Row::Summary(_)))
    }

    pub fn back(&mut self) -> bool {
        std::mem::take(&mut self.reading)
    }

    pub fn log(&mut self, job: &str, read: Result<String, String>) {
        let steps: &[Step] = self
            .ran
            .iter()
            .find(|check| check.job.as_deref() == Some(job))
            .map_or(&[], |check| &check.steps);
        let held = match read {
            Ok(text) => Held::Read(log::read(&text, steps)),
            Err(reason) => Held::Refused(reason),
        };
        self.held.insert(job.to_owned(), held);
        if self.selected().and_then(|check| check.job.as_deref()) == Some(job) {
            self.settle();
        }
    }

    pub fn copied(&self) -> Option<String> {
        if self.reading {
            return self.printed.get(self.line).filter(|text| !text.is_empty()).cloned();
        }
        let group = self.group().map(|group| self.groups[group].0.clone());

        self.selected().map(|check| check.name.clone()).or(group)
    }

    pub fn tab_at(&self, column: u16, row: u16) -> Option<Tab> {
        self.heading.tab_at(self.area, column, row)
    }

    /// A click: on a workflow's arrow it folds, on a workflow or a check it
    /// steps in, and beside the list it moves the cursor and does what the
    /// row it lands on is for. Returns what is now wanted from the forge.
    pub fn click(&mut self, column: u16, row: u16) -> Option<Wanted> {
        let place = Position::new(column, row);
        if let Some((_, failed)) = self.buttons.iter().find(|(button, _)| button.contains(place)) {
            let (run, _) = self.run_under_cursor()?;
            return Some(Wanted::Rerun { run, failed: *failed });
        }
        if self.detail.contains(place) {
            let line = self.scroll + usize::from(row - self.detail.y);
            let carried = self.parts.get(..=line)?.iter().rev();
            let line = line - carried.take_while(|part| **part == Part::More).count();
            let part = self.parts.get(line).copied().filter(|part| *part != Part::Still)?;
            self.reading = true;
            self.line = line;
            return match part {
                Part::Printed | Part::File(_) | Part::Noted(_) => None,
                _ => self.open(),
            };
        }
        if !self.list.contains(place) || row < self.list.y + SUMMARY {
            return None;
        }
        let line = self.top + usize::from(row - self.list.y - SUMMARY);
        self.rows().get(line)?;
        self.reading = false;
        self.go(line);

        self.open()
    }

    pub fn hover(&mut self, column: u16, row: u16) {
        self.pointer = Some(Position::new(column, row));
    }

    pub fn wheel(&mut self, column: u16, row: u16, down: bool) {
        let over = self.detail.contains(Position::new(column, row));
        let beside = over && !self.parts.is_empty();
        let reading = std::mem::replace(&mut self.reading, beside);
        for _ in 0..if beside { WHEEL } else { 1 } {
            self.run(if down { Action::Next } else { Action::Previous });
        }
        if !over {
            self.reading = reading;
        }
    }

    pub fn status(&self) -> String {
        let total = self.ran.len();
        if let Some(group) = self.group().filter(|_| self.reading) {
            let name = &self.groups[group].0;
            return format!("{name} · line {}/{}", self.line + 1, self.parts.len().max(1));
        }
        let Some(check) = self.selected() else {
            return match total {
                0 => "no checks".to_owned(),
                1 => "1 check".to_owned(),
                total => format!("{total} checks"),
            };
        };
        if self.reading {
            return format!("{} · line {}/{}", check.name, self.line + 1, self.parts.len().max(1));
        }
        let position = self
            .ran
            .iter()
            .position(|other| std::ptr::eq(other, check))
            .map_or(0, |index| index + 1);

        format!("check {position}/{total}")
    }

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn tone(&self, state: CheckState) -> (&'static str, Rgb) {
        let tints = self.heading.colors.tints;
        match state {
            CheckState::Passed => (icon::PASSED, tints.added_text),
            CheckState::Failed => (icon::FAILED, tints.removed_text),
            CheckState::Pending | CheckState::Running => (icon::RUNNING, tints.attention),
            CheckState::Cancelled => (icon::CANCELLED, tints.muted),
            CheckState::Skipped => (icon::SKIPPED, tints.muted),
        }
    }

    fn glyph(&self, state: CheckState) -> Span<'static> {
        let (glyph, color) = self.tone(state);

        Span::styled(glyph, Self::ink(color))
    }

    fn took(
        &self,
        state: CheckState,
        started: Option<Timestamp>,
        ended: Option<Timestamp>,
    ) -> String {
        let running = matches!(state, CheckState::Running);
        let (Some(started), Some(ended)) = (started, ended.or(running.then_some(self.now))) else {
            return String::new();
        };
        if state == CheckState::Skipped {
            return String::new();
        }

        lasted(ended.as_second() - started.as_second())
    }

    fn tally(&self, members: &[usize]) -> Vec<Span<'static>> {
        let mut spans = Vec::new();
        for state in STATES {
            let count = members.iter().filter(|index| self.ran[**index].state == state).count();
            if count > 0 {
                let (glyph, color) = self.tone(state);
                spans.push(Span::styled(format!(" {glyph} {count}"), Self::ink(color)));
            }
        }

        spans
    }

    fn summary(&self, width: usize) -> [Line<'static>; 2] {
        let muted = Self::ink(self.heading.colors.tints.muted);
        let everything: Vec<usize> = (0..self.ran.len()).collect();
        let mut words: Vec<Span<'static>> = Vec::new();
        let mut bar: Vec<Span<'static>> = vec![Span::raw(" ")];
        let room = width.saturating_sub(2);
        let mut drawn = 0;
        let mut counted = 0;
        for state in STATES {
            let count = everything.iter().filter(|index| self.ran[**index].state == state).count();
            if count == 0 {
                continue;
            }
            let (_, color) = self.tone(state);
            let word = match state {
                CheckState::Failed => "failed",
                CheckState::Cancelled => "cancelled",
                CheckState::Running => "running",
                CheckState::Pending => "waiting",
                CheckState::Skipped => "skipped",
                CheckState::Passed => "passed",
            };
            if !words.is_empty() {
                words.push(Span::styled(" · ", muted));
            }
            words.push(Span::styled(format!("{count} {word}"), Self::ink(color)));
            counted += count;
            let reached = (counted * room).div_ceil(self.ran.len().max(1)).min(room);
            let cells = reached.saturating_sub(drawn).max(1).min(room.saturating_sub(drawn));
            bar.push(Span::styled(BAR.repeat(cells), Self::ink(color)));
            drawn += cells;
        }
        words.insert(0, Span::raw(" "));

        [Line::from(words), Line::from(bar)]
    }

    fn listed(&self, width: usize) -> Vec<Line<'static>> {
        let tints = self.heading.colors.tints;
        let muted = Self::ink(tints.muted);
        let accent = if self.reading { muted } else { Self::ink(self.heading.colors.accent) };
        let mut lines = Vec::new();
        for (index, row) in self.rows().into_iter().enumerate() {
            let chosen = index == self.cursor;
            let mark = Span::styled(if chosen { CURSOR } else { " " }, accent);
            let line = match row {
                Row::Summary(_) => {
                    let named = if chosen {
                        Style::new().add_modifier(Modifier::BOLD)
                    } else {
                        Style::new()
                    };

                    Line::from(vec![
                        mark,
                        Span::raw("  "),
                        Span::styled(icon::SUMMARY, muted),
                        Span::raw(" "),
                        Span::styled("Summary", named),
                    ])
                }
                Row::Group(group) => {
                    let (name, members) = &self.groups[group];
                    let fold =
                        if self.folded.contains(name) { icon::SHUT } else { icon::OPEN_BELOW };
                    let tally = self.tally(members);
                    let tallied: usize = tally.iter().map(Span::width).sum();
                    let name = fit(name, width.saturating_sub(4 + tallied + 1));
                    let gap =
                        width.saturating_sub(3 + Span::raw(name.as_str()).width() + tallied + 1);
                    let mut spans = vec![
                        mark,
                        Span::styled(format!("{fold} "), muted),
                        Span::styled(name, Style::new().add_modifier(Modifier::BOLD)),
                        Span::raw(" ".repeat(gap)),
                    ];
                    spans.extend(tally);

                    Line::from(spans)
                }
                Row::Check(check) => {
                    let check = &self.ran[check];
                    let took = self.took(check.state, check.started, check.completed);
                    let name = fit(&check.name, width.saturating_sub(6 + took.len() + 2));
                    let gap =
                        width.saturating_sub(5 + Span::raw(name.as_str()).width() + took.len() + 1);
                    let named = if chosen {
                        Style::new().add_modifier(Modifier::BOLD)
                    } else {
                        Style::new()
                    };

                    Line::from(vec![
                        mark,
                        Span::raw("  "),
                        self.glyph(check.state),
                        Span::raw(" "),
                        Span::styled(name, named),
                        Span::raw(" ".repeat(gap)),
                        Span::styled(took, muted),
                    ])
                }
            };
            lines.push(line);
        }

        lines
    }

    fn digest(&self, index: usize) -> String {
        let listed = self.group().and_then(|group| self.flowing(group)).and_then(|run| match self
            .kept
            .get(&run.id)?
        {
            Kept::Listed(artifacts) => artifacts.get(index),
            Kept::Asked | Kept::Refused(_) => None,
        });

        listed.map_or_else(String::new, |file| file.digest.clone().unwrap_or(file.name.clone()))
    }

    fn headed(&self, group: usize) -> Vec<Line<'static>> {
        let muted = Self::ink(self.heading.colors.tints.muted);
        let (name, members) = &self.groups[group];
        let worst = members.iter().map(|index| self.ran[*index].state).max().unwrap_or_default();
        let (_, color) = self.tone(worst);
        let run = self.flowing(group);
        let mut title = vec![
            Span::raw(" "),
            self.glyph(worst),
            Span::raw(" "),
            Span::styled(name.clone(), Style::new().add_modifier(Modifier::BOLD)),
        ];
        if let Some(run) = run {
            title.push(Span::styled(format!("  #{}", run.number), muted));
        }
        let started = members.iter().filter_map(|index| self.ran[*index].started).min();
        let ended = members.iter().filter_map(|index| self.ran[*index].completed).max();
        let started = started.or(run.and_then(|run| run.started));
        let done = worst != CheckState::Running && worst != CheckState::Pending;
        let ended = if done { ended } else { Some(self.now) };
        let mut standing = vec![Span::raw("   "), Span::styled(word(worst), Self::ink(color))];
        if let (Some(started), Some(ended)) = (started, ended) {
            let joined = if done { " in " } else { " for " };
            let took = lasted(ended.as_second() - started.as_second());
            standing.push(Span::styled(format!("{joined}{took}"), Self::ink(color)));
        }
        if let Some(run) = run {
            if !run.event.is_empty() {
                standing.push(Span::styled(format!(" · {}", run.event), muted));
            }
            if let Some(actor) = &run.actor {
                standing.push(Span::styled(format!(" · {actor}"), muted));
            }
            if run.attempt > 1 {
                standing.push(Span::styled(format!(" · attempt {}", run.attempt), muted));
            }
        }
        if let Some(when) = started {
            standing.push(Span::styled(format!(" · {}", ago(when, self.now)), muted));
        }

        vec![Line::from(title), Line::from(standing), Line::default()]
    }

    fn jobs(
        &self,
        group: usize,
        width: usize,
        lines: &mut Vec<Line<'static>>,
        parts: &mut Vec<Part>,
    ) {
        let muted = Self::ink(self.heading.colors.tints.muted);
        let mut members = self.groups[group].1.clone();
        members.sort_by_key(|index| (self.ran[*index].started.is_none(), self.ran[*index].started));
        let shared = |index: usize| {
            let base = matrix(&self.ran[index].name)?;
            let alike: Vec<usize> = members
                .iter()
                .copied()
                .filter(|other| matrix(&self.ran[*other].name) == Some(base))
                .collect();

            (alike.len() > 1).then_some((base, alike))
        };
        let row = |indent: usize, fold: Option<&str>, state, name: String, took: String| {
            let lead = fold.map_or_else(|| " ".repeat(indent), |fold| format!(" {fold} "));
            let name = fit(&name, width.saturating_sub(indent + 3 + took.len() + 2));
            let used = indent + 2 + Span::raw(name.as_str()).width() + took.len() + 1;

            Line::from(vec![
                Span::styled(lead, muted),
                self.glyph(state),
                Span::raw(" "),
                Span::raw(name),
                Span::raw(" ".repeat(width.saturating_sub(used))),
                Span::styled(took, muted),
            ])
        };
        lines.push(Line::styled("   Jobs", Style::new().add_modifier(Modifier::BOLD)));
        parts.push(Part::Still);
        let mut drawn: BTreeSet<&str> = BTreeSet::new();
        for index in members.iter().copied() {
            let check = &self.ran[index];
            let took = self.took(check.state, check.started, check.completed);
            let Some((base, alike)) = shared(index) else {
                lines.push(row(3, None, check.state, check.name.clone(), took));
                parts.push(Part::Job(index));
                continue;
            };
            if !drawn.insert(base) {
                continue;
            }
            let open = self.spread.contains(base);
            let worst = alike.iter().map(|other| self.ran[*other].state).max().unwrap_or_default();
            let longest = alike
                .iter()
                .filter_map(|other| {
                    let other = &self.ran[*other];
                    Some(other.completed?.as_second() - other.started?.as_second())
                })
                .max()
                .map_or_else(String::new, lasted);
            let fold = if open { icon::OPEN_BELOW } else { icon::SHUT };
            let name = format!("{base} · {} jobs", alike.len());
            lines.push(row(3, Some(fold), worst, name, longest));
            parts.push(Part::Matrix(index));
            for other in alike.into_iter().filter(|_| open) {
                let check = &self.ran[other];
                let took = self.took(check.state, check.started, check.completed);
                lines.push(row(5, None, check.state, check.name.clone(), took));
                parts.push(Part::Job(other));
            }
        }
        lines.push(Line::default());
        parts.push(Part::Still);
    }

    fn noted(
        &self,
        group: usize,
        width: usize,
        lines: &mut Vec<Line<'static>>,
        parts: &mut Vec<Part>,
    ) {
        let tints = self.heading.colors.tints;
        let muted = Self::ink(tints.muted);
        let members = &self.groups[group].1;
        let noted: Vec<(usize, &crate::model::Annotation)> = members
            .iter()
            .flat_map(|index| self.ran[*index].annotations.iter().map(|noted| (*index, noted)))
            .collect();
        if noted.is_empty() {
            return;
        }
        let counted = [
            (Severity::Failure, "error"),
            (Severity::Warning, "warning"),
            (Severity::Notice, "notice"),
        ]
        .into_iter()
        .filter_map(|(severity, word)| {
            match noted.iter().filter(|(_, noted)| noted.severity == severity).count() {
                0 => None,
                1 => Some(format!("1 {word}")),
                count => Some(format!("{count} {word}s")),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
        lines.push(Line::from(vec![
            Span::styled("   Annotations", Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {counted}"), muted),
        ]));
        parts.push(Part::Still);
        for (index, noted) in noted {
            let color = match noted.severity {
                Severity::Failure => tints.removed_text,
                Severity::Warning => tints.attention,
                Severity::Notice => self.heading.colors.accent,
            };
            lines.push(Line::from(vec![
                Span::styled(format!("   {} ", icon::TROUBLE), Self::ink(color)),
                Span::styled(
                    format!("{}: ", self.ran[index].name),
                    Style::new().add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{}:{}", noted.path, noted.line)),
            ]));
            parts.push(Part::Job(index));
            if let Some(title) = &noted.title {
                lines.push(Line::raw(format!("     {title}")));
                parts.push(Part::More);
            }
            for said in wrapped(&noted.message, width.saturating_sub(6)) {
                lines.push(Line::styled(format!("     {said}"), muted));
                parts.push(Part::More);
            }
        }
        lines.push(Line::default());
        parts.push(Part::Still);
    }

    fn files(
        &self,
        group: usize,
        width: usize,
        lines: &mut Vec<Line<'static>>,
        parts: &mut Vec<Part>,
    ) {
        let muted = Self::ink(self.heading.colors.tints.muted);
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let Some(kept) = self.flowing(group).and_then(|run| self.kept.get(&run.id)) else {
            return;
        };
        let said = match kept {
            Kept::Listed(artifacts) if artifacts.is_empty() => return,
            Kept::Listed(artifacts) => format!("  {}", artifacts.len()),
            Kept::Asked => "  reading…".to_owned(),
            Kept::Refused(reason) => format!("  {reason}"),
        };
        lines.push(Line::from(vec![Span::styled("   Artifacts", bold), Span::styled(said, muted)]));
        parts.push(Part::Still);
        let Kept::Listed(artifacts) = kept else {
            return;
        };
        for (index, file) in artifacts.iter().enumerate() {
            let size = if file.expired { "expired".to_owned() } else { sized(file.size) };
            let name = fit(&file.name, width.saturating_sub(3 + size.len() + 2));
            let used = 3 + Span::raw(name.as_str()).width() + size.len() + 1;
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::raw(name),
                Span::raw(" ".repeat(width.saturating_sub(used))),
                Span::styled(size, muted),
            ]));
            parts.push(Part::File(index));
        }
    }

    fn overview(&self, group: usize, width: usize) -> (Vec<Line<'static>>, Vec<Part>) {
        let tints = self.heading.colors.tints;
        let mut lines = self.headed(group);
        let mut parts = vec![Part::Still; lines.len()];
        if let Some((_, failed)) = self.run_under_cursor() {
            let button = Style::new()
                .bg(Color::from(tints.gutter))
                .fg(Color::from(tints.foreground))
                .add_modifier(Modifier::BOLD);
            let mut spans = vec![Span::raw(" ".repeat(usize::from(INSET)))];
            for (_, words) in offered(failed) {
                spans.push(Span::styled(*words, button));
                spans.push(Span::raw(" ".repeat(usize::from(BETWEEN))));
            }
            lines.push(Line::from(spans));
            parts.push(Part::Buttons);
            lines.push(Line::default());
            parts.push(Part::Still);
        }
        self.jobs(group, width, &mut lines, &mut parts);
        self.noted(group, width, &mut lines, &mut parts);
        self.files(group, width, &mut lines, &mut parts);

        (lines, parts)
    }

    fn about(&self, check: &Check, width: usize) -> Vec<(Line<'static>, Part)> {
        let tints = self.heading.colors.tints;
        let muted = Self::ink(tints.muted);
        let (_, color) = self.tone(check.state);
        let word = word(check.state);
        let took = self.took(check.state, check.started, check.completed);
        let mut standing = vec![Span::raw("   "), Span::styled(word, Self::ink(color))];
        if !took.is_empty() {
            let joined = if check.state == CheckState::Running { " for " } else { " in " };
            standing.push(Span::styled(format!("{joined}{took}"), Self::ink(color)));
        }
        if let Some(group) = &check.group {
            standing.push(Span::styled(format!(" · {group}"), muted));
        }
        if let Some(when) = check.completed.or(check.started) {
            standing.push(Span::styled(format!(" · {}", ago(when, self.now)), muted));
        }
        let named = Line::from(vec![
            Span::raw(" "),
            self.glyph(check.state),
            Span::raw(" "),
            Span::styled(check.name.clone(), Style::new().add_modifier(Modifier::BOLD)),
        ]);
        let mut lines = vec![(named, Part::Still), (Line::from(standing), Part::Still)];
        if let Some(summary) = &check.summary {
            let summary = Line::from(vec![Span::raw("   "), Span::raw(summary.clone())]);
            lines.push((summary, Part::Still));
        }
        lines.push((Line::default(), Part::Still));
        for (index, noted) in check.annotations.iter().enumerate() {
            let color = match noted.severity {
                Severity::Failure => tints.removed_text,
                Severity::Warning => tints.attention,
                Severity::Notice => self.heading.colors.accent,
            };
            let placed = Line::from(vec![
                Span::styled(format!(" {} ", icon::TROUBLE), Self::ink(color)),
                Span::raw(format!("{}:{}", noted.path, noted.line)),
            ]);
            lines.push((placed, Part::Noted(index)));
            if let Some(title) = &noted.title {
                lines.push((Line::raw(format!("   {title}")), Part::More));
            }
            for said in wrapped(&noted.message, width.saturating_sub(4)) {
                lines.push((Line::styled(format!("   {said}"), muted), Part::More));
            }
        }
        if !check.annotations.is_empty() {
            lines.push((Line::default(), Part::Still));
        }

        lines
    }

    fn printed(&self, line: &log::Line, indent: usize) -> Line<'static> {
        let tints = self.heading.colors.tints;
        let whole = match line.level {
            Level::Error => Some(Self::ink(tints.removed_text).add_modifier(Modifier::BOLD)),
            Level::Warning => Some(Self::ink(tints.attention)),
            Level::Notice | Level::Command => Some(Self::ink(self.heading.colors.accent)),
            Level::Plain => None,
        };
        let mut spans = vec![Span::raw(" ".repeat(indent))];
        for run in &line.runs {
            let mut style = Style::new();
            match run.paint {
                Some(Paint::Indexed(index)) => style = style.fg(Color::Indexed(index)),
                Some(Paint::Exact(red, green, blue)) => {
                    style = style.fg(Color::Rgb(red, green, blue));
                }
                None => {}
            }
            if run.bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            spans.push(Span::styled(run.text.clone(), whole.unwrap_or(style)));
        }

        Line::from(spans)
    }

    fn section(
        &self,
        step: usize,
        entries: &[Entry],
        lines: &mut Vec<(Line<'static>, Level)>,
        parts: &mut Vec<Part>,
    ) {
        let muted = Self::ink(self.heading.colors.tints.muted);
        if entries.is_empty() {
            lines.push((Line::styled("       printed nothing", muted), Level::Plain));
            parts.push(Part::Still);
        }
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Line(line) => {
                    lines.push((self.printed(line, 5), line.level));
                    parts.push(Part::Printed);
                }
                Entry::Group { title, lines: folded } => {
                    let open = self.unfolded.contains(&(step, index));
                    let fold = if open { icon::OPEN_BELOW } else { icon::SHUT };
                    let level = if entry.failed() { Level::Warning } else { Level::Plain };
                    lines.push((
                        Line::from(vec![
                            Span::styled(format!("     {fold} "), muted),
                            Span::styled(title.clone(), muted),
                        ]),
                        level,
                    ));
                    parts.push(Part::Group(step, index));
                    if open {
                        for line in folded {
                            lines.push((self.printed(line, 7), line.level));
                            parts.push(Part::Printed);
                        }
                    }
                }
            }
        }
    }

    fn shown(&self, width: usize) -> (Vec<(Line<'static>, Level)>, Vec<Part>) {
        let (mut lines, mut parts) = match (self.selected(), self.group()) {
            (Some(check), _) => self.job(check, width),
            (None, Some(group)) => {
                let (lines, parts) = self.overview(group, width);
                (lines.into_iter().map(|line| (line, Level::Plain)).collect(), parts)
            }
            (None, None) => return (Vec::new(), Vec::new()),
        };
        if self.list.is_empty() && !self.detail.is_empty() {
            let back = Line::styled(format!(" {BACK}"), Self::ink(self.heading.colors.accent));
            lines.splice(0..0, [(back, Level::Plain), (Line::default(), Level::Plain)]);
            parts.splice(0..0, [Part::Back, Part::Still]);
        }

        (lines, parts)
    }

    fn job(&self, check: &Check, width: usize) -> (Vec<(Line<'static>, Level)>, Vec<Part>) {
        let tints = self.heading.colors.tints;
        let muted = Self::ink(tints.muted);
        let (lines, mut parts): (Vec<Line<'static>>, Vec<Part>) =
            self.about(check, width).into_iter().unzip();
        let mut lines: Vec<(Line<'static>, Level)> =
            lines.into_iter().map(|line| (line, Level::Plain)).collect();
        let held = check.job.as_ref().and_then(|job| self.held.get(job));
        let say =
            |words: String, lines: &mut Vec<(Line<'static>, Level)>, parts: &mut Vec<Part>| {
                lines.push((Line::styled(format!("   {words}"), muted), Level::Plain));
                parts.push(Part::Still);
            };
        for (index, step) in check.steps.iter().enumerate() {
            let open = self.steps.contains(&index);
            let fold = if open { icon::OPEN_BELOW } else { icon::SHUT };
            let took = self.took(step.state, step.started, step.completed);
            let name = fit(&step.name, width.saturating_sub(6 + took.len() + 2));
            let gap = width.saturating_sub(5 + Span::raw(name.as_str()).width() + took.len() + 1);
            let named = match step.state {
                CheckState::Skipped => muted,
                _ => Style::new(),
            };
            lines.push((
                Line::from(vec![
                    Span::styled(format!(" {fold} "), muted),
                    self.glyph(step.state),
                    Span::raw(" "),
                    Span::styled(name, named),
                    Span::raw(" ".repeat(gap)),
                    Span::styled(took, muted),
                ]),
                Level::Plain,
            ));
            parts.push(Part::Step(index));
            if !open {
                continue;
            }
            match held {
                Some(Held::Read(sections)) => {
                    let entries = sections.get(index).map_or(&[][..], Vec::as_slice);
                    self.section(index, entries, &mut lines, &mut parts);
                }
                Some(Held::Asked) => say("    reading the log…".to_owned(), &mut lines, &mut parts),
                Some(Held::Refused(reason)) => say(format!("    {reason}"), &mut lines, &mut parts),
                None => {
                    say("    Enter on the check reads its log".to_owned(), &mut lines, &mut parts);
                }
            }
        }
        if !check.steps.is_empty() {
            return (lines, parts);
        }
        match held {
            Some(Held::Read(sections)) => {
                for (index, entries) in sections.iter().enumerate() {
                    self.section(index, entries, &mut lines, &mut parts);
                }
            }
            Some(Held::Asked) => say("reading the log…".to_owned(), &mut lines, &mut parts),
            Some(Held::Refused(reason)) => say(reason.clone(), &mut lines, &mut parts),
            None if check.job.is_some() && self.features.has(Feature::Logs) => {
                say("Enter reads the log".to_owned(), &mut lines, &mut parts);
            }
            None if check.url.is_some() => {
                say(
                    "There is no log to read here: o opens it in the browser".to_owned(),
                    &mut lines,
                    &mut parts,
                );
            }
            None => say("There is no log to read here".to_owned(), &mut lines, &mut parts),
        }

        (lines, parts)
    }

    fn panes(&self, body: Rect) -> (Rect, Rect) {
        if body.width < WIDE {
            let none = Rect { width: 0, ..body };
            return if self.reading { (none, body) } else { (body, none) };
        }
        let list = (body.width / 3).clamp(NARROWEST, WIDEST);

        (
            Rect { width: list, ..body },
            Rect { x: body.x + list + 2, width: body.width - list - 2, ..body },
        )
    }

    fn draw_list(&mut self, buffer: &mut Buffer) {
        let width = usize::from(self.list.width);
        for (line, y) in self.summary(width).iter().zip(self.list.y..self.list.bottom()) {
            buffer.set_line(self.list.x, y, line, self.list.width);
        }
        let rows = Rect {
            y: self.list.y + SUMMARY.min(self.list.height),
            height: self.list.height.saturating_sub(SUMMARY),
            ..self.list
        };
        let lines = self.listed(width);
        let tall = usize::from(rows.height);
        if self.cursor < self.top + 1 {
            self.top = self.cursor.saturating_sub(1);
        }
        if self.cursor + 2 > self.top + tall {
            self.top = self.cursor + 2 - tall.min(self.cursor + 2);
        }
        self.top = self.top.min(lines.len().saturating_sub(tall));
        let tints = self.heading.colors.tints;
        for (index, (line, y)) in lines
            .iter()
            .enumerate()
            .skip(self.top)
            .zip(rows.y..rows.bottom())
            .map(|((index, line), y)| (index, (line, y)))
        {
            buffer.set_line(rows.x, y, line, rows.width);
            if index == self.cursor && !self.reading {
                let row = Rect { x: rows.x, y, width: rows.width, height: 1 };
                buffer.set_style(
                    row,
                    Style::new().bg(Color::from(tints.under_cursor(tints.background))),
                );
            }
        }
    }

    fn draw_detail(&mut self, buffer: &mut Buffer) {
        let tints = self.heading.colors.tints;
        let (lines, parts) = self.shown(usize::from(self.detail.width));
        if self.seeking {
            self.seek(&lines, &parts);
        }
        self.line = self.line.min(parts.len().saturating_sub(1));
        let tall = usize::from(self.detail.height);
        let carried = parts.iter().skip(self.line + 1).take_while(|part| **part == Part::More);
        let end = self.line + carried.count();
        if self.reading {
            let first = parts
                .iter()
                .position(|part| !matches!(part, Part::Still | Part::More | Part::Buttons));
            if end + 3 > self.scroll + tall {
                self.scroll = (end + 3).saturating_sub(tall);
            }
            if self.line < self.scroll + 2 {
                self.scroll = self.line.saturating_sub(2);
            }
            if first == Some(self.line) && end < tall {
                self.scroll = 0;
            }
        }
        self.scroll = self.scroll.min(lines.len().saturating_sub(tall));
        let mut buttons = Vec::new();
        for (index, ((line, _), y)) in lines
            .iter()
            .enumerate()
            .skip(self.scroll)
            .zip(self.detail.y..self.detail.bottom())
            .map(|((index, line), y)| (index, (line, y)))
        {
            buffer.set_line(self.detail.x, y, line, self.detail.width);
            if parts[index] == Part::Buttons {
                let failed = self.run_under_cursor().is_some_and(|(_, failed)| failed);
                let mut x = self.detail.x + INSET;
                for (failed, words) in offered(failed) {
                    let wide = u16::try_from(words.len()).unwrap_or(u16::MAX);
                    let button = Rect { x, y, width: wide, height: 1 }.intersection(self.detail);
                    if self.pointer.is_some_and(|pointer| button.contains(pointer)) {
                        let lit = Style::new()
                            .bg(Color::from(self.heading.colors.accent))
                            .fg(Color::from(tints.background));
                        buffer.set_style(button, lit);
                    }
                    buttons.push((button, *failed));
                    x = x.saturating_add(wide + BETWEEN);
                }
            }
            if (self.line..=end).contains(&index) && self.reading {
                let row = Rect { x: self.detail.x, y, width: self.detail.width, height: 1 };
                buffer.set_style(
                    row,
                    Style::new().bg(Color::from(tints.under_cursor(tints.background))),
                );
            }
        }
        self.buttons = buttons;
        self.printed = lines
            .iter()
            .zip(&parts)
            .map(|((line, _), part)| match part {
                Part::Printed => {
                    let text: String =
                        line.spans.iter().map(|span| span.content.as_ref()).collect();
                    text.trim().to_owned()
                }
                Part::File(index) => self.digest(*index),
                Part::Noted(index) => self
                    .selected()
                    .and_then(|check| check.annotations.get(*index))
                    .map_or_else(String::new, |noted| noted.message.clone()),
                _ => String::new(),
            })
            .collect();
        self.parts = parts;
    }
}

fn word(state: CheckState) -> &'static str {
    match state {
        CheckState::Passed => "passed",
        CheckState::Failed => "failed",
        CheckState::Running => "running",
        CheckState::Pending => "waiting",
        CheckState::Cancelled => "cancelled",
        CheckState::Skipped => "skipped",
    }
}

fn offered(failed: bool) -> &'static [(bool, &'static str)] {
    if failed {
        &[(true, " Re-run failed jobs "), (false, " Re-run all jobs ")]
    } else {
        &[(false, " Re-run all jobs ")]
    }
}

fn labelled(check: &Check, among: &[Check]) -> String {
    let name = check.group.as_deref().unwrap_or(UNGROUPED);
    let Some(run) = &check.run else {
        return name.to_owned();
    };
    let others = || {
        among
            .iter()
            .filter(|other| other.group == check.group)
            .filter_map(|other| other.run.as_ref())
    };
    if others().all(|other| other.id == run.id) {
        return name.to_owned();
    }
    if others().all(|other| other.id == run.id || other.event != run.event) {
        return format!("{name} · {}", run.event);
    }

    format!("{name} · #{}", run.number)
}

fn wrapped(text: &str, room: usize) -> Vec<String> {
    let room = room.max(1);
    let mut lines: Vec<String> = Vec::new();
    for said in text.lines().filter(|said| !said.trim().is_empty()) {
        let mut line = String::new();
        for word in said.split_whitespace() {
            let needed = Span::raw(line.as_str()).width() + 1 + Span::raw(word).width();
            if !line.is_empty() && needed > room {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    if lines.len() > WRAPPED {
        lines.truncate(WRAPPED);
        lines.push("…".to_owned());
    }

    lines
}

fn matrix(name: &str) -> Option<&str> {
    let (base, rest) = name.split_once(" (")?;

    rest.ends_with(')').then_some(base)
}

fn sized(bytes: u64) -> String {
    let (unit, name) = match bytes {
        0..KILO => return format!("{bytes} B"),
        KILO..MEGA => (KILO, "KB"),
        MEGA..GIGA => (MEGA, "MB"),
        _ => (GIGA, "GB"),
    };
    let hundredths = bytes.saturating_mul(100) / unit;
    let (whole, part) = (hundredths / 100, hundredths % 100);
    match whole {
        0..10 => format!("{whole}.{part:02} {name}"),
        10..100 => format!("{whole}.{} {name}", part / 10),
        _ => format!("{whole} {name}"),
    }
}

fn lasted(seconds: i64) -> String {
    match seconds.max(0) {
        seconds @ 0..60 => format!("{seconds}s"),
        seconds @ 60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        seconds => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
    }
}

fn fit(text: &str, room: usize) -> String {
    if Span::raw(text).width() <= room {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(room.saturating_sub(1)).collect();
    cut.push('…');

    cut
}

impl Widget for &mut Checks {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let tints = self.heading.colors.tints;
        let base = Style::new().bg(Color::from(tints.background)).fg(Color::from(tints.foreground));
        buffer.set_style(area, base);
        self.area = area;
        self.heading.draw(Tab::Checks, area, buffer);
        let body = Rect {
            x: area.x + MARGIN - 1,
            y: area.y + (Heading::TALL + 1).min(area.height),
            width: area.width.saturating_sub(2 * (MARGIN - 1)),
            height: area.height.saturating_sub(Heading::TALL + 1),
        };
        (self.list, self.detail) = self.panes(body);
        if body.is_empty() {
            return;
        }
        if self.ran.is_empty() {
            let words =
                Line::styled("No checks ran on this pull request", Checks::ink(tints.muted));
            buffer.set_line(body.x + MARGIN, body.y, &words, body.width);
            return;
        }
        if !self.list.is_empty() {
            self.draw_list(buffer);
        }
        if !self.detail.is_empty() {
            self.draw_detail(buffer);
        }
        if !self.list.is_empty() && !self.detail.is_empty() {
            for y in body.y..body.bottom() {
                buffer.set_string(self.list.right(), y, RULE, Checks::ink(tints.gutter));
            }
        }
    }
}
