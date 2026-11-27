//! A pull request's diff on screen: Sift's review inside Glean's footer, palette and keys.

use std::path::PathBuf;

use hints::Footer;
use keys::{Key, Keymap, Pending, Pressed};
use picker::{Outcome, Picker};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::MouseEvent;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Widget;
use sift::git::Content;
use sift::theme::{Theme, Tints};
use sift::ui::{Presentation, Request, Result, Review};

use crate::checkout::Changes;
use crate::diff::{self, Action, Target};
use crate::model::PullRequest;

const COMMANDS: &str = "command";
const LINES: &str = "line";
const FILES: &str = "file";

/// What a key asks of the program beyond the diff itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Asked {
    #[default]
    Nothing,
    Back,
    Quit,
    Browse,
    Copy(String),
    Peek {
        path: PathBuf,
        line: Option<usize>,
    },
}

/// A pull request under review: its changes in Sift's review, the palette
/// over it, the footer under it, and the keys that reach them.
pub struct Reviewing {
    pull_request: PullRequest,
    review: Review,
    files: Vec<PathBuf>,
    palette: Picker<Target>,
    picking: &'static str,
    keymap: Keymap<Action>,
    pending: Pending,
    notice: Option<String>,
    tints: Tints,
}

impl Reviewing {
    pub fn new(
        pull_request: PullRequest,
        changes: Changes,
        presentation: Presentation,
        theme: Theme,
        keymap: Keymap<Action>,
    ) -> Result<Self> {
        let tints = theme.tints;

        Ok(Self {
            pull_request,
            review: Review::new(changes.changes, presentation, theme)?,
            files: changes.files,
            palette: Picker::new(tints.picker()),
            picking: COMMANDS,
            keymap,
            pending: Pending::default(),
            notice: None,
            tints,
        })
    }

    pub const fn pull_request(&self) -> &PullRequest {
        &self.pull_request
    }

    pub fn notify(&mut self, notice: impl Into<String>) {
        self.notice = Some(notice.into());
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

        let holding = self.review.holding();
        match self.keymap.press(&mut self.pending, key, &holding) {
            Pressed::Command { command, count } => self.act(command, count),
            Pressed::Pending | Pressed::Nothing => Ok(Asked::Nothing),
        }
    }

    pub fn mouse(&mut self, mouse: MouseEvent) -> Result<()> {
        self.pending.clear();
        if self.palette.is_open() {
            return Ok(());
        }

        self.review.mouse(mouse)
    }

    fn act(&mut self, action: Action, count: Option<usize>) -> Result<Asked> {
        let holding = self.review.holding();
        match action {
            Action::Diff(command) => {
                let request = self.review.repeated(command, count)?;
                return Ok(Self::answer(request));
            }
            Action::Palette => self.pick(COMMANDS, diff::commands(&self.keymap, &holding)),
            Action::GoToLine => self.pick(LINES, diff::commands(&self.keymap, &holding)),
            Action::FindFile => self.pick(FILES, diff::files(self.review.paths(), &self.files)),
            Action::Back => return Ok(Asked::Back),
            Action::Browse => return Ok(Asked::Browse),
            Action::Quit => return Ok(Asked::Quit),
        }

        Ok(Asked::Nothing)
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
                Ok(Self::answer(self.review.show(&path, line)?))
            }
        }
    }

    fn answer(request: Request) -> Asked {
        match request {
            Request::Copy(text) => Asked::Copy(text),
            Request::Open { path, line } => Asked::Peek { path, line },
            Request::Nothing | Request::Viewed(_) | Request::Unviewed(_) => Asked::Nothing,
        }
    }

    fn footer(&self) -> Footer {
        let holding = self.review.holding();
        let status = format!(
            "#{} {} · {}",
            self.pull_request.number,
            self.pull_request.title,
            self.review.status()
        );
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
        let [above, bottom] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
        (&mut self.review).render(above, buffer);
        (&self.footer()).render(bottom, buffer);
        (&self.palette).render(area, buffer);
    }
}
