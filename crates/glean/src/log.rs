//! A job's log, cut into the steps that printed it and the groups they folded their output into.

use jiff::Timestamp;

use crate::model::{CheckState, Step};

const MARK: &str = "##[";
const COMMAND: &str = "[command]";
const CLEANUP: &str = "Post job cleanup.";
const ESCAPE: char = '\u{1b}';
const BELL: char = '\u{7}';
const BRIGHT: u8 = 8;

/// What a line of a log is, as the runner marked it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Level {
    #[default]
    Plain,
    Command,
    Notice,
    Warning,
    Error,
}

/// A colour a job printed in: one of the terminal's own, or an exact one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Paint {
    Indexed(u8),
    Exact(u8, u8, u8),
}

/// A stretch of a line printed one way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: String,
    pub paint: Option<Paint>,
    pub bold: bool,
}

/// One line a job printed, without its timestamp and with its colours kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Line {
    pub level: Level,
    pub runs: Vec<Run>,
}

impl Line {
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

/// What a step printed: a line on its own, or lines the job folded under a title.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Entry {
    Line(Line),
    Group { title: String, lines: Vec<Line> },
}

impl Entry {
    pub fn failed(&self) -> bool {
        match self {
            Self::Line(line) => line.level == Level::Error,
            Self::Group { lines, .. } => lines.iter().any(|line| line.level == Level::Error),
        }
    }
}

enum Marked {
    Line(Line),
    Open(String),
    Shut,
    Nothing,
}

#[derive(Default)]
struct Pen {
    paint: Option<Paint>,
    bold: bool,
}

impl Pen {
    fn set(&mut self, codes: &str) {
        let mut codes = codes.split(';').map(|code| code.parse::<u8>().unwrap_or(0));
        while let Some(code) = codes.next() {
            match code {
                0 => *self = Self::default(),
                1 => self.bold = true,
                22 => self.bold = false,
                30..=37 => self.paint = Some(Paint::Indexed(code - 30)),
                90..=97 => self.paint = Some(Paint::Indexed(code - 90 + BRIGHT)),
                39 => self.paint = None,
                38 | 48 => {
                    let paint = match codes.next() {
                        Some(5) => codes.next().map(Paint::Indexed),
                        Some(2) => match (codes.next(), codes.next(), codes.next()) {
                            (Some(red), Some(green), Some(blue)) => {
                                Some(Paint::Exact(red, green, blue))
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    if code == 38 {
                        self.paint = paint;
                    }
                }
                _ => {}
            }
        }
    }
}

fn runs(text: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut pen = Pen::default();
    let mut characters = text.chars().peekable();
    let mut current = String::new();
    let mut flush = |current: &mut String, pen: &Pen| {
        if !current.is_empty() {
            runs.push(Run { text: std::mem::take(current), paint: pen.paint, bold: pen.bold });
        }
    };
    while let Some(character) = characters.next() {
        if character != ESCAPE {
            if character == '\t' {
                current.push_str("    ");
            } else if !character.is_control() {
                current.push(character);
            }
            continue;
        }
        match characters.next() {
            Some('[') => {
                let mut codes = String::new();
                let mut last = None;
                for next in characters.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        last = Some(next);
                        break;
                    }
                    codes.push(next);
                }
                if last == Some('m') {
                    flush(&mut current, &pen);
                    pen.set(&codes);
                }
            }
            Some(']') => {
                while let Some(next) = characters.next() {
                    if next == BELL || (next == ESCAPE && characters.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    flush(&mut current, &pen);

    runs
}

fn marked(text: &str) -> Marked {
    if let Some(ran) = text.strip_prefix(COMMAND) {
        return Marked::Line(Line { level: Level::Command, runs: runs(ran) });
    }
    let Some(rest) = text.strip_prefix(MARK) else {
        return Marked::Line(Line { level: Level::Plain, runs: runs(text) });
    };
    let Some((word, said)) = rest.split_once(']') else {
        return Marked::Line(Line { level: Level::Plain, runs: runs(text) });
    };
    let level = match word {
        "group" => return Marked::Open(Line { level: Level::Plain, runs: runs(said) }.text()),
        "endgroup" => return Marked::Shut,
        "error" => Level::Error,
        "warning" => Level::Warning,
        "notice" => Level::Notice,
        "command" => Level::Command,
        "debug" | "section" => Level::Plain,
        _ => return Marked::Nothing,
    };

    Marked::Line(Line { level, runs: runs(said) })
}

fn stamped(line: &str) -> (Option<Timestamp>, &str) {
    let line = line.trim_start_matches('\u{feff}');
    match line.split_once(' ') {
        Some((stamp, rest)) => match stamp.parse::<Timestamp>() {
            Ok(at) => (Some(at), rest),
            Err(_) => (None, line),
        },
        None => match line.parse::<Timestamp>() {
            Ok(at) => (Some(at), ""),
            Err(_) => (None, line),
        },
    }
}

fn begun(steps: &[Step], index: usize) -> Option<i64> {
    steps.get(index).and_then(|step| step.started).map(Timestamp::as_second)
}

/// Cuts a job's log into one list of entries a step, in the steps' order. A
/// log says when each line was printed but not which step printed it, so a
/// line goes to the last step that had started by then; steps that started
/// within the same second are told apart by the group or the cleanup line
/// each opens with.
pub fn read(text: &str, steps: &[Step]) -> Vec<Vec<Entry>> {
    let mut sections: Vec<Vec<Entry>> = vec![Vec::new(); steps.len().max(1)];
    let mut current = 0;
    let mut group: Option<(String, Vec<Line>)> = None;
    for line in text.lines() {
        let (at, rest) = stamped(line);
        let marked = marked(rest);
        if let Some(at) = at.map(Timestamp::as_second) {
            let opens = match &marked {
                Marked::Open(_) => group.is_none(),
                Marked::Line(line) => line.text() == CLEANUP,
                Marked::Shut | Marked::Nothing => false,
            };
            let mut moved = false;
            while let Some(next) = begun(steps, current + 1) {
                let skipped = steps[current].state == CheckState::Skipped;
                let due = at > next || (at == next && ((opens && !moved) || skipped));
                if !due {
                    break;
                }
                if let Some((title, lines)) = group.take() {
                    sections[current].push(Entry::Group { title, lines });
                }
                current += 1;
                moved = true;
            }
        }
        match (marked, &mut group) {
            (Marked::Nothing, _) => {}
            (Marked::Open(title), held) => {
                if let Some((title, lines)) = held.take() {
                    sections[current].push(Entry::Group { title, lines });
                }
                *held = Some((title, Vec::new()));
            }
            (Marked::Shut, held) => {
                if let Some((title, lines)) = held.take() {
                    sections[current].push(Entry::Group { title, lines });
                }
            }
            (Marked::Line(line), Some((_, lines))) => lines.push(line),
            (Marked::Line(line), None) => sections[current].push(Entry::Line(line)),
        }
    }
    if let Some((title, lines)) = group {
        sections[current].push(Entry::Group { title, lines });
    }

    sections
}
