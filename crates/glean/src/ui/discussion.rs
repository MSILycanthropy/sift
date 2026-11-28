//! A thread of review comments, drawn in the diff under the line or above the file it was written on.

use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use sift::syntax::Syntax;
use sift::ui::{Anchor, Annotation, Body, Draw};

use crate::model::{Placement, Thread};
use crate::ui::{Colors, Markdown, ago};

const YOU: &str = "you";

/// One comment of a thread as it is drawn: who said it, how long ago, and
/// what they said.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Said {
    author: String,
    age: String,
    pending: bool,
    body: String,
}

/// A thread's comments as the body of an annotation: each under its
/// author's name, with its Markdown drawn. The lines last drawn are kept for
/// the width they were drawn at, since a diff asks for them on every frame.
#[derive(Debug)]
pub struct Discussion {
    comments: Vec<Said>,
    colors: Colors,
    syntax: Syntax,
    drawn: Mutex<Option<(u16, Vec<Line<'static>>)>>,
}

impl PartialEq for Discussion {
    fn eq(&self, other: &Self) -> bool {
        (&self.comments, self.colors, &self.syntax)
            == (&other.comments, other.colors, &other.syntax)
    }
}

impl Eq for Discussion {}

impl Hash for Discussion {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.comments.hash(state);
        self.colors.hash(state);
        self.syntax.hash(state);
    }
}

/// What a thread is drawn with, and who is reading it when.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reading {
    pub viewer: Option<String>,
    pub now: Timestamp,
    pub colors: Colors,
    pub syntax: Syntax,
}

impl Reading {
    pub fn annotations(&self, threads: &[Thread]) -> Vec<Annotation> {
        threads.iter().filter_map(|thread| self.annotation(thread)).collect()
    }

    fn annotation(&self, thread: &Thread) -> Option<Annotation> {
        let anchor = match &thread.placement {
            Placement::Lines { side, lines } => {
                Anchor::line(thread.path.clone(), *side, *lines.end())
            }
            Placement::File => Anchor::file(thread.path.clone()),
            Placement::Outdated { .. } => return None,
        };
        let first = thread.comments.first()?;
        let comments = match thread.comments.len() {
            1 => "1 comment".to_owned(),
            comments => format!("{comments} comments"),
        };
        let resolved = if thread.resolved { " · resolved" } else { "" };

        Some(Annotation {
            id: thread.id.clone(),
            anchor,
            heading: format!("{} · {comments}{resolved}", self.name(&first.author)),
            body: Body::new(self.discussion(thread)),
            faded: thread.resolved,
            collapsed: thread.resolved,
        })
    }

    fn discussion(&self, thread: &Thread) -> Discussion {
        let comments = thread.comments.iter().map(|comment| Said {
            author: self.name(&comment.author),
            age: ago(comment.created, self.now),
            pending: comment.pending,
            body: comment.body.trim().to_owned(),
        });

        Discussion {
            comments: comments.collect(),
            colors: self.colors,
            syntax: self.syntax.clone(),
            drawn: Mutex::new(None),
        }
    }

    fn name(&self, login: &str) -> String {
        if self.viewer.as_deref() == Some(login) { YOU.to_owned() } else { login.to_owned() }
    }
}

impl Discussion {
    fn lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut drawn = self.drawn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((kept, lines)) = drawn.as_ref()
            && *kept == width
        {
            return lines.clone();
        }

        let muted = Style::new().fg(Color::from(self.colors.tints.muted));
        let markdown = Markdown { colors: self.colors, syntax: &self.syntax };
        let mut lines = Vec::new();
        for (index, said) in self.comments.iter().enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            let person = Style::new()
                .fg(Color::from(self.colors.person(&said.author)))
                .add_modifier(Modifier::BOLD);
            let mut heading = vec![
                Span::styled(said.author.clone(), person),
                Span::styled(format!("  {}", said.age), muted),
            ];
            if said.pending {
                let waiting = Style::new().fg(Color::from(self.colors.tints.attention));
                heading.push(Span::styled("  pending", waiting));
            }
            lines.push(Line::from(heading));
            lines.extend(markdown.lines(&said.body, usize::from(width)));
        }
        *drawn = Some((width, lines.clone()));

        lines
    }
}

impl Draw for Discussion {
    fn height(&self, width: u16) -> u16 {
        u16::try_from(self.lines(width).len()).unwrap_or(u16::MAX)
    }

    fn render(&self, area: Rect, buffer: &mut Buffer) {
        for (line, y) in self.lines(area.width).iter().zip(area.y..area.bottom()) {
            buffer.set_line(area.x, y, line, area.width);
        }
    }
}
