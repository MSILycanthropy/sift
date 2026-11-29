//! A pull request's diff on screen: Sift's review inside Glean's footer, palette and keys.

use std::path::{Path, PathBuf};

use hints::Footer;
use keys::{Key, Keymap, Pending, Pressed};
use picker::{Outcome, Picker};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Widget;
use sift::git::Content;
use sift::theme::{Theme, Tints};
use sift::ui::{Presentation, Request, Result, Review};

use crate::checkout::Changes;
use crate::diff::{self, Action, Target};
use crate::model::{Placement, PullRequest, Thread};
use crate::ui::{Heading, Reading, Tab};

const COMMANDS: &str = "command";
const LINES: &str = "line";
const FILES: &str = "file";
const YOURSELF: &str = "yourself";

/// What a key asks of the program beyond the diff itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Asked {
    #[default]
    Nothing,
    Conversation,
    Back,
    Quit,
    Browse,
    Copy(String),
    Mark {
        path: PathBuf,
        viewed: bool,
    },
    Reply {
        thread: String,
        author: String,
    },
    Resolve {
        thread: String,
        resolved: bool,
    },
    Peek {
        path: PathBuf,
        line: Option<usize>,
    },
}

/// A pull request under review: its changes in Sift's review, the palette
/// over it, the footer under it, and the keys that reach them. It counts the
/// viewed marks on their way to the forge, since what the forge says about
/// marks is stale until they have all landed.
pub struct Reviewing {
    heading: Heading,
    review: Review,
    files: Vec<PathBuf>,
    outdated: Vec<PathBuf>,
    threads: Vec<Thread>,
    marking: usize,
    palette: Picker<Target>,
    picking: &'static str,
    keymap: Keymap<Action>,
    pending: Pending,
    notice: Option<String>,
    area: Rect,
    tints: Tints,
}

impl Reviewing {
    pub fn new(
        heading: Heading,
        changes: Changes,
        presentation: Presentation,
        theme: Theme,
        keymap: Keymap<Action>,
    ) -> Result<Self> {
        let tints = theme.tints;

        Ok(Self {
            heading,
            review: Review::new(changes.changes, presentation, theme)?,
            files: changes.files,
            outdated: Vec::new(),
            threads: Vec::new(),
            marking: 0,
            palette: Picker::new(tints.picker()),
            picking: COMMANDS,
            keymap,
            pending: Pending::default(),
            notice: None,
            area: Rect::default(),
            tints,
        })
    }

    pub const fn pull_request(&self) -> &PullRequest {
        &self.heading.pull_request
    }

    pub fn notify(&mut self, notice: impl Into<String>) {
        self.notice = Some(notice.into());
    }

    pub fn discuss(&mut self, reading: &Reading, threads: &[Thread]) -> Result<()> {
        self.outdated = threads
            .iter()
            .filter(|thread| matches!(thread.placement, Placement::Outdated { .. }))
            .map(|thread| thread.path.clone())
            .collect();
        self.threads = threads.to_vec();

        self.review.annotate(reading.annotations(threads))
    }

    pub fn viewed(&mut self, paths: Vec<PathBuf>) {
        if self.marking == 0 {
            self.review.replace_viewed(paths);
        }
    }

    pub fn marked(&mut self, path: &Path, viewed: bool, refused: Option<String>) {
        self.marking = self.marking.saturating_sub(1);
        let Some(reason) = refused else {
            return;
        };
        let mut kept: Vec<PathBuf> = self
            .review
            .paths()
            .into_iter()
            .filter(|kept| kept != path && self.review.is_viewed(kept))
            .collect();
        if !viewed {
            kept.push(path.to_path_buf());
        }
        self.review.replace_viewed(kept);
        self.notice = Some(reason);
    }

    pub fn peek(&mut self, path: PathBuf, content: &Content, line: Option<usize>) -> Result<()> {
        self.review.peek(path, content, line)
    }

    pub fn key(&mut self, key: Key) -> Result<Asked> {
        self.notice = None;
        if self.palette.is_open() {
            return match self.palette.key(key) {
                Outcome::Typed => {
                    let query = self.palette.query().to_owned();
                    self.palette.search(sift::frame::located(&query).0);
                    if self.picking != FILES {
                        self.palette.lead(diff::leading(&query));
                    }
                    Ok(Asked::Nothing)
                }
                Outcome::Chosen { target, query } => self.chosen(target, &query),
                Outcome::Closed | Outcome::Nothing => Ok(Asked::Nothing),
            };
        }

        let holding = self.holding();
        match self.keymap.press(&mut self.pending, key, &holding) {
            Pressed::Command { command, count } => self.act(command, count),
            Pressed::Pending | Pressed::Nothing => Ok(Asked::Nothing),
        }
    }

    pub fn mouse(&mut self, mouse: MouseEvent) -> Result<Asked> {
        self.pending.clear();
        if self.palette.is_open() {
            return Ok(Asked::Nothing);
        }
        let pressed = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let tab = self.heading.tab_at(self.area, mouse.column, mouse.row).filter(|_| pressed);
        if tab == Some(Tab::Conversation) {
            return Ok(Asked::Conversation);
        }
        self.review.mouse(mouse)?;

        Ok(Asked::Nothing)
    }

    fn act(&mut self, action: Action, count: Option<usize>) -> Result<Asked> {
        let holding = self.holding();
        match action {
            Action::Diff(command) => {
                let request = self.review.repeated(command, count)?;
                return Ok(self.answer(request));
            }
            Action::Palette => self.pick(COMMANDS, diff::commands(&self.keymap, &holding)),
            Action::GoToLine => self.pick(LINES, diff::commands(&self.keymap, &holding)),
            Action::FindFile => self.pick(FILES, diff::files(self.review.paths(), &self.files)),
            Action::Conversation => return Ok(Asked::Conversation),
            Action::Reply | Action::Resolve => return Ok(self.thread(action)),
            Action::Back => return Ok(Asked::Back),
            Action::Browse => return Ok(Asked::Browse),
            Action::Quit => return Ok(Asked::Quit),
        }

        Ok(Asked::Nothing)
    }

    fn holding(&self) -> Vec<&'static str> {
        let mut holding = self.review.holding();
        if self.under().is_some() {
            holding.push(diff::THREAD);
        }

        holding
    }

    fn under(&self) -> Option<&Thread> {
        let under = self.review.annotation()?;

        self.threads.iter().find(|thread| thread.id == under.id)
    }

    fn thread(&mut self, action: Action) -> Asked {
        let Some(thread) = self.under() else {
            self.notice = Some("the cursor is not on a thread".to_owned());
            return Asked::Nothing;
        };
        if action == Action::Resolve {
            return Asked::Resolve { thread: thread.id.clone(), resolved: !thread.resolved };
        }
        let author = match thread.comments.first() {
            Some(first) if Some(&first.author) == self.heading.viewer.as_ref() => {
                YOURSELF.to_owned()
            }
            Some(first) => first.author.clone(),
            None => String::new(),
        };

        Asked::Reply { thread: thread.id.clone(), author }
    }

    fn pick(&mut self, title: &'static str, entries: Vec<picker::Entry<Target>>) {
        self.picking = title;
        self.palette.open(title, entries);
    }

    fn chosen(&mut self, target: Target, query: &str) -> Result<Asked> {
        match target {
            Target::Action(action) => self.act(action, None),
            Target::Line(line) => {
                self.review.go_to_line(line)?;
                Ok(Asked::Nothing)
            }
            Target::File(path) => {
                let line = sift::frame::located(query).1;
                let request = self.review.show(&path, line)?;
                Ok(self.answer(request))
            }
        }
    }

    fn answer(&mut self, request: Request) -> Asked {
        let (path, viewed) = match request {
            Request::Copy(text) => return Asked::Copy(text),
            Request::Open { path, line } => return Asked::Peek { path, line },
            Request::Nothing => return Asked::Nothing,
            Request::Viewed(path) => (path, true),
            Request::Unviewed(path) => (path, false),
        };
        self.marking += 1;

        Asked::Mark { path, viewed }
    }

    fn footer(&self) -> Footer {
        let holding = self.holding();
        let path = self.review.path();
        let status = match self
            .outdated
            .iter()
            .filter(|outdated| Some(outdated.as_path()) == path)
            .count()
        {
            0 => self.review.status(),
            1 => format!("{} · 1 outdated thread", self.review.status()),
            outdated => format!("{} · {outdated} outdated threads", self.review.status()),
        };
        let footer = Footer {
            status: Line::raw(status),
            notice: self.notice.clone(),
            styles: self.tints.footer(),
            ..Footer::picking(&self.keymap, &self.pending, &holding, &diff::HINTED)
        };

        self.palette.hinting(footer)
    }
}

impl Widget for &mut Reviewing {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let [top, above, bottom] = Layout::vertical([
            Constraint::Length(Heading::TALL),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(area);
        self.area = area;
        self.heading.draw(Tab::Files, top, buffer);
        (&mut self.review).render(above, buffer);
        (&self.footer()).render(bottom, buffer);
        (&self.palette).render(area, buffer);
    }
}
