//! The box a comment is written in: what it answers, the Markdown typed so far, and sending it.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use editor::Editor;
use keys::Key;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Widget};
use sift::diff::Side;
use sift::syntax::Syntax;

use crate::model::Verdict;
use crate::ui::{Colors, Markdown};

const SHORTEST: u16 = 5;

/// What a comment is written on: the pull request itself, a thread on its
/// diff, opened by someone, lines of the diff no thread is on yet, the
/// review as a whole as it is submitted with a verdict, or a comment already
/// made that is being changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    PullRequest,
    Thread { id: String, author: String },
    Lines { path: PathBuf, side: Side, lines: RangeInclusive<usize> },
    Review(Verdict),
    Edit { comment: String, threaded: bool },
}

/// What a key in the box amounted to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Written {
    #[default]
    Nothing,
    Cancelled,
    Sent(String),
}

/// A comment being written. Once sent it takes no more keys until the forge
/// refuses it, so what was typed is never lost to a failure.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Composer {
    subject: Subject,
    editor: Editor,
    sending: bool,
    colors: Colors,
    syntax: Syntax,
}

impl Composer {
    pub fn new(subject: Subject, colors: Colors, syntax: Syntax) -> Self {
        let base = Style::new()
            .fg(Color::from(colors.tints.foreground))
            .bg(Color::from(colors.tints.background));
        let styles = editor::Styles {
            base,
            cursor: base.add_modifier(Modifier::REVERSED),
            selection: base.bg(Color::from(colors.tints.gutter)),
        };

        Self { subject, editor: Editor::new(styles), sending: false, colors, syntax }
    }

    #[must_use]
    pub fn holding(mut self, text: &str) -> Self {
        if self.editor.insert(text) {
            self.colour();
        }

        self
    }

    pub const fn subject(&self) -> &Subject {
        &self.subject
    }

    pub fn text(&self) -> String {
        self.editor.text()
    }

    pub const fn is_sending(&self) -> bool {
        self.sending
    }

    pub const fn refuse(&mut self) {
        self.sending = false;
    }

    pub fn key(&mut self, key: Key) -> Written {
        if self.sending {
            return Written::Nothing;
        }
        let control = key.modifiers() == KeyModifiers::CONTROL;
        match key.code() {
            KeyCode::Esc => return Written::Cancelled,
            KeyCode::Char('c') if control => return Written::Cancelled,
            KeyCode::Char('s') if control => {
                let text = self.editor.text();
                let wordless = self.subject == Subject::Review(Verdict::Approve);
                if text.trim().is_empty() && !wordless {
                    return Written::Nothing;
                }
                self.sending = true;
                return Written::Sent(text.trim().to_owned());
            }
            _ => {}
        }
        if self.editor.key(key) {
            self.colour();
        }

        Written::Nothing
    }

    pub fn paste(&mut self, text: &str) {
        if !self.sending && self.editor.insert(text) {
            self.colour();
        }
    }

    fn colour(&mut self) {
        let markdown = Markdown { colors: self.colors, syntax: &self.syntax };
        let marks = markdown.marks(self.editor.lines());
        self.editor.mark(marks);
    }

    fn title(&self) -> String {
        match &self.subject {
            Subject::PullRequest => " Comment on this pull request ".to_owned(),
            Subject::Thread { author, .. } => format!(" Reply to {author} "),
            Subject::Lines { path, lines, .. } if lines.start() == lines.end() => {
                format!(" Comment on {}:{} ", path.display(), lines.end())
            }
            Subject::Lines { path, lines, .. } => {
                format!(" Comment on {}:{}-{} ", path.display(), lines.start(), lines.end())
            }
            Subject::Edit { .. } => " Edit your comment ".to_owned(),
            Subject::Review(Verdict::Comment) => " Submit your pending review ".to_owned(),
            Subject::Review(Verdict::Approve) => " Approve ".to_owned(),
            Subject::Review(Verdict::RequestChanges) => " Request changes ".to_owned(),
        }
    }

    fn keys(&self) -> Line<'static> {
        let muted = Style::new().fg(Color::from(self.colors.tints.muted));
        if self.sending {
            return Line::from(Span::styled(" sending… ", muted));
        }
        let key = Style::new().fg(Color::from(self.colors.tints.attention));

        Line::from(vec![
            Span::styled(" C-s", key),
            Span::styled(" send · ", muted),
            Span::styled("Esc", key),
            Span::styled(" cancel ", muted),
        ])
    }
}

impl Widget for &mut Composer {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let inner_width = area.width.saturating_sub(4);
        let wanted = self.editor.rows(inner_width).saturating_add(2);
        let tallest = (area.height / 2).max(SHORTEST);
        let height = wanted.clamp(SHORTEST, tallest).min(area.height);
        let boxed = Rect { y: area.bottom() - height, height, ..area };
        if boxed.width < 8 || boxed.height < 3 {
            return;
        }
        let base = Style::new()
            .fg(Color::from(self.colors.tints.foreground))
            .bg(Color::from(self.colors.tints.background));
        let edge = base.fg(Color::from(self.colors.accent));
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(edge)
            .style(base)
            .title(Span::styled(self.title(), edge.add_modifier(Modifier::BOLD)))
            .title_bottom(self.keys().alignment(Alignment::Right));
        let inner = block.inner(boxed);
        Clear.render(boxed, buffer);
        block.render(boxed, buffer);
        self.editor
            .render(Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner }, buffer);
    }
}
