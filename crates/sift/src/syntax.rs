//! Syntax highlighting for a snapshot, as coloured byte spans per line.

use std::ffi::OsStr;
use std::fmt::Display;
use std::ops::Range;
use std::path::Path;

use lumis::highlights::HIGHLIGHT_NAMES;
use lumis::languages::{Language, LanguageConfig};
use lumis::themes::{self, Style, UnderlineStyle};
use lumis::vendor::tree_sitter_highlight::{
    self, HighlightConfiguration, HighlightEvent, Highlighter, Interrupt,
};

use crate::diff::{Decoration, Highlight, Highlighting, Source, Span};
use hue::Rgb;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no syntax theme is named {0}; the bundled ones are {names}", names = Syntax::names().collect::<Vec<_>>().join(", "))]
    UnknownTheme(String),
    #[error("could not highlight {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: tree_sitter_highlight::Error,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

/// A theme's colour and decoration for every highlight name a grammar can
/// report, by the index tree-sitter reports it under.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Syntax {
    paints: Vec<Paint>,
    foreground: Paint,
}

/// How a theme paints one highlight name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Paint {
    pub color: Rgb,
    pub decoration: Decoration,
}

impl Default for Syntax {
    fn default() -> Self {
        Self::named("tokyonight_night").expect("the vendored Tokyo Night theme parses")
    }
}

/// The largest source, in bytes, that is parsed whole even when only some of
/// its lines are wanted. A larger one is parsed a stretch at a time, each
/// stretch on its own, unless most of its lines are wanted.
const WHOLE: usize = 64 * 1024;

impl Syntax {
    pub fn names() -> impl Iterator<Item = &'static str> {
        themes::available_themes().map(|theme| theme.name.as_str())
    }

    #[expect(
        clippy::missing_panics_doc,
        reason = "only bundled themes are read, and each has a #rrggbb normal foreground"
    )]
    pub fn named(name: &str) -> Result<Self> {
        let theme = themes::get(name).map_err(|_| Error::UnknownTheme(name.to_owned()))?;
        let foreground = rgb(theme.fg().expect("every bundled theme has a normal foreground"));
        let paints = HIGHLIGHT_NAMES
            .iter()
            .map(|name| {
                theme.get_style(name).map_or(
                    Paint { color: foreground, decoration: Decoration::default() },
                    |style| Paint {
                        color: style.fg.as_deref().map_or(foreground, rgb),
                        decoration: decoration(style),
                    },
                )
            })
            .collect();

        Ok(Self { paints, foreground: Paint { color: foreground, ..Paint::default() } })
    }

    pub fn foreground(&self) -> Paint {
        self.foreground
    }

    pub fn paint(&self, name: &str) -> Paint {
        let mut name = name;
        loop {
            if let Some(index) = HIGHLIGHT_NAMES.iter().position(|known| *known == name) {
                return self.paints.get(index).copied().unwrap_or(self.foreground);
            }
            match name.rsplit_once('.') {
                Some((parent, _)) => name = parent,
                None => return self.foreground,
            }
        }
    }

    pub fn highlight(&self, source: &Source, path: &Path) -> Result<Highlighting> {
        self.highlight_with(source, grammar(source, path), &path.display())
    }

    pub fn highlight_as(&self, source: &Source, language: &str) -> Result<Highlighting> {
        let grammar = from_token(&language.to_lowercase()).map(|language| language.config());
        self.highlight_with(source, grammar, &language)
    }

    fn highlight_with(
        &self,
        source: &Source,
        grammar: Option<&'static HighlightConfiguration>,
        name: &dyn Display,
    ) -> Result<Highlighting> {
        self.stretches(source, grammar, name, std::slice::from_ref(&(0..source.len())))
    }

    pub fn highlight_lines(
        &self,
        source: &Source,
        path: &Path,
        lines: &[Range<usize>],
    ) -> Result<Highlighting> {
        let wanted: usize = lines.iter().map(Range::len).sum();
        if source.text().len() <= WHOLE || 2 * wanted > source.len() {
            self.highlight(source, path)
        } else {
            self.stretches(source, grammar(source, path), &path.display(), lines)
        }
    }

    fn stretches(
        &self,
        source: &Source,
        grammar: Option<&'static HighlightConfiguration>,
        name: &dyn Display,
        stretches: &[Range<usize>],
    ) -> Result<Highlighting> {
        let mut highlighter = Highlighter::new();
        let mut coloured = vec![Vec::new(); source.len()];

        let enclosing = enclosing(source, stretches);
        for (stretch, enclosing) in stretches.iter().zip(&enclosing) {
            if stretch.is_empty() {
                continue;
            }
            let mut text = String::new();
            for line in enclosing {
                text.push_str(source.line(*line));
                text.push('\n');
            }
            text.push_str(source.slice(stretch.clone()));

            let runs = match grammar {
                Some(grammar) => self
                    .runs(&mut highlighter, &text, grammar)
                    .map_err(|error| Error::Parse { path: name.to_string(), source: error })?,
                None => vec![(0..text.len(), self.foreground)],
            };
            let lines = enclosing.iter().copied().chain(stretch.clone());
            let split = split_into_lines(&text, lines.map(|line| source.line(line)), &runs);
            for (line, highlights) in stretch.clone().zip(split.into_iter().skip(enclosing.len())) {
                coloured[line] = highlights;
            }
        }

        Ok(Highlighting::new(coloured))
    }

    fn runs(
        &self,
        highlighter: &mut Highlighter,
        text: &str,
        grammar: &HighlightConfiguration,
    ) -> std::result::Result<Vec<(Range<usize>, Paint)>, tree_sitter_highlight::Error> {
        let mut stack: Vec<Paint> = Vec::new();
        let mut runs: Vec<(Range<usize>, Paint)> = Vec::new();
        let events =
            highlighter.highlight(grammar, text.as_bytes(), Interrupt::none(), |token| {
                from_token(token).map(|language| language.config())
            })?;

        for event in events {
            match event? {
                HighlightEvent::HighlightStart { highlight, .. } => {
                    stack.push(self.paints.get(highlight.0).copied().unwrap_or(self.foreground));
                }
                HighlightEvent::HighlightEnd => {
                    stack.pop();
                }
                HighlightEvent::Source { start, end } => {
                    let paint = stack.last().copied().unwrap_or(self.foreground);
                    match runs.last_mut() {
                        Some((range, last)) if *last == paint && range.end == start => {
                            range.end = end;
                        }
                        _ => runs.push((start..end, paint)),
                    }
                }
            }
        }

        Ok(runs)
    }
}

fn grammar(source: &Source, path: &Path) -> Option<&'static HighlightConfiguration> {
    let lowercase = |part: Option<&OsStr>| part.and_then(OsStr::to_str).map(str::to_lowercase);

    lowercase(path.extension())
        .and_then(|token| from_token(&token))
        .or_else(|| lowercase(path.file_name()).and_then(|token| from_token(&token)))
        .or_else(|| interpreter(source).and_then(from_token))
        .map(|language| language.config())
}

fn from_token(token: &str) -> Option<Language> {
    let canonical = match token {
        "gemspec" | "ru" => "ruby",
        "rhtml" => "erb",
        "zsh" => "bash",
        other => other,
    };

    canonical.parse::<Language>().ok().filter(|language| *language != Language::PlainText)
}

fn interpreter(source: &Source) -> Option<&str> {
    let first = source.lines().next()?.strip_prefix("#!")?;
    let mut words = first.split_whitespace();
    let program = words.next()?.rsplit('/').next()?;
    let program =
        if program == "env" { words.find(|word| !word.starts_with('-'))? } else { program };

    Some(program.trim_end_matches(|character: char| character.is_ascii_digit() || character == '.'))
}

fn enclosing(source: &Source, stretches: &[Range<usize>]) -> Vec<Vec<usize>> {
    let mut starts: Vec<(usize, usize)> =
        stretches.iter().enumerate().map(|(index, stretch)| (stretch.start, index)).collect();
    starts.sort_unstable();
    let mut starts = starts.into_iter().peekable();

    let mut enclosing = vec![Vec::new(); stretches.len()];
    let mut open: Vec<(usize, usize)> = Vec::new();
    for (line, text) in source.lines().enumerate() {
        if starts.peek().is_none() {
            break;
        }
        let indentation = (!text.trim().is_empty()).then(|| text.len() - text.trim_start().len());
        if let Some(indentation) = indentation {
            while open.last().is_some_and(|(depth, _)| *depth >= indentation) {
                open.pop();
            }
        }
        while let Some((_, stretch)) = starts.next_if(|(start, _)| *start == line) {
            enclosing[stretch] = open.iter().map(|(_, line)| *line).collect();
        }
        if let Some(indentation) = indentation {
            open.push((indentation, line));
        }
    }

    enclosing
}

fn split_into_lines<'a>(
    text: &str,
    lines: impl Iterator<Item = &'a str>,
    runs: &[(Range<usize>, Paint)],
) -> Vec<Vec<Highlight>> {
    let text = text.as_bytes();
    let mut split = Vec::new();
    let mut runs = runs.iter().peekable();
    let mut start = 0;

    for line in lines {
        let end = start + line.len();
        let mut highlights: Vec<Highlight> = Vec::new();
        while runs.next_if(|(range, _)| range.end <= start).is_some() {}
        for (range, paint) in runs.clone() {
            if range.start >= end {
                break;
            }
            let span =
                Span { start: range.start.max(start) - start, end: range.end.min(end) - start };
            if span.start < span.end {
                highlights.push(Highlight {
                    span,
                    color: paint.color,
                    decoration: paint.decoration,
                });
            }
        }
        split.push(highlights);

        start = end;
        if text.get(start) == Some(&b'\r') {
            start += 1;
        }
        start += 1;
    }

    split
}

fn decoration(style: &Style) -> Decoration {
    Decoration {
        bold: style.bold,
        italic: style.italic,
        underline: style.text_decoration.underline != UnderlineStyle::None,
        strikethrough: style.text_decoration.strikethrough,
    }
}

fn rgb(hex: &str) -> Rgb {
    let channel = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
            .expect("bundled themes write every colour as #rrggbb")
    };
    Rgb::new(channel(1), channel(3), channel(5))
}
