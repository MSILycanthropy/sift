//! The Glean binary.

use std::process::ExitCode;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use clap::Parser;
use glean::config::Config;
use glean::frame::{self, Action};
use glean::github::{Client, Page};
use glean::model::{Filter, Repository, Standing};
use glean::ui::{Colors, Listing};
use hints::Footer;
use host::{Event, Session};
use jiff::Timestamp;
use keys::{Key, Keymap, Pending, Pressed};
use picker::{Outcome, Picker};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use sift::theme::{Scheme, Tints};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Model(#[from] glean::model::Error),
    #[error(transparent)]
    GitHub(#[from] glean::github::Error),
    #[error(transparent)]
    Config(#[from] config::Error),
    #[error(transparent)]
    Keys(#[from] keys::Error),
    #[error(transparent)]
    Diff(#[from] sift::frame::Error),
    #[error(transparent)]
    Host(#[from] host::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Parser)]
#[command(version, about = "Pull requests for the GitHub repository you're in.")]
struct Arguments {
    #[arg(
        value_name = "OWNER/NAME",
        help = "The repository to list, instead of the one the current directory's remotes name"
    )]
    repository: Option<Repository>,
    #[command(flatten, next_help_heading = "Settings, also keys in config.toml")]
    config: Config,
    #[command(flatten, next_help_heading = "Diff settings, also keys under [diff] in config.toml")]
    diff: sift::config::Config,
}

fn main() -> ExitCode {
    match list(Arguments::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("glean: {error}");
            ExitCode::FAILURE
        }
    }
}

const FRAME: Duration = Duration::from_millis(16);

/// Everything the loop wakes for.
enum Message {
    Terminal(Event),
    Listed(glean::github::Result<Page>),
    Stood(glean::github::Result<Vec<(String, Standing)>>),
    Settled,
}

impl From<Event> for Message {
    fn from(event: Event) -> Self {
        Self::Terminal(event)
    }
}

fn list(arguments: Arguments) -> Result<()> {
    let config = config(&arguments)?;
    let base = frame::keymap()?;
    let keymap = frame::rebound(&base, &config.keys)?;
    let diff = sift::frame::keymap()?;
    config.keys.unknown(keymap.names().chain(diff.names()))?;
    let repository = match arguments.repository {
        Some(repository) => repository,
        None => Repository::of(&std::env::current_dir()?)?,
    };
    let client = Client::signed_in()?;
    let filter = config.filter.unwrap_or_default().into();
    let scheme = config.diff.theme.unwrap_or_default();
    let slots = match scheme {
        Scheme::Terminal => Colors::slots(),
        Scheme::TokyoNight => Vec::new(),
    };

    let (sender, messages) = channel();
    let mut session = Session::open(&slots, sender.clone())?;
    let colors = match scheme {
        Scheme::Terminal => Colors::from_palette(session.palette()),
        Scheme::TokyoNight => Colors::default(),
    };
    let tints = colors.tints;
    load(client, repository.clone(), filter, sender);
    let mut listing = Listing::new(repository, filter, colors);
    listing.label(config.labels.unwrap_or_default());
    let mut screen = Screen {
        listing,
        palette: Picker::new(tints.picker()),
        keymap,
        pending: Pending::default(),
        notice: None,
        tints,
    };

    session.draw(|frame| screen.draw(frame))?;
    loop {
        let message = if screen.listing.waiting() {
            match messages.recv_timeout(FRAME) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            match messages.recv() {
                Ok(message) => Some(message),
                Err(_) => return Ok(()),
            }
        };
        let Some(message) = message else {
            session.draw(|frame| screen.draw(frame))?;
            continue;
        };
        match message {
            Message::Terminal(Event::Key(key)) => {
                if screen.key(key) == Some(Action::Quit) {
                    return Ok(());
                }
            }
            Message::Terminal(Event::Mouse(mouse)) => screen.mouse(mouse),
            Message::Terminal(Event::Resize | Event::Paste(_)) => {}
            Message::Listed(Ok(page)) => screen.listing.list(page.pull_requests),
            Message::Listed(Err(error)) => screen.listing.fail(error.to_string()),
            Message::Stood(Ok(standings)) => {
                for (id, standing) in standings {
                    screen.listing.stand(&id, standing);
                }
            }
            Message::Stood(Err(error)) => screen.notice = Some(error.to_string()),
            Message::Settled => screen.listing.settle(),
        }
        session.draw(|frame| screen.draw(frame))?;
    }
}

fn load(client: Client, repository: Repository, filter: Filter, sender: Sender<Message>) {
    thread::Builder::new()
        .name("list".to_owned())
        .spawn(move || {
            let listed = client.pull_requests(&repository, filter, None);
            let ids: Vec<String> = listed
                .iter()
                .flat_map(|page| &page.pull_requests)
                .map(|pull_request| pull_request.id.clone())
                .collect();
            if sender.send(Message::Listed(listed)).is_err() {
                return;
            }
            for answer in client.standings(&ids) {
                if sender.send(Message::Stood(answer)).is_err() {
                    return;
                }
            }
            let _ = sender.send(Message::Settled);
        })
        .expect("the list thread cannot fail to start");
}

/// Everything on screen: the list, the palette over it, the footer under it,
/// and the keys that reach them.
struct Screen {
    listing: Listing,
    palette: Picker<Action>,
    keymap: Keymap<Action>,
    pending: Pending,
    notice: Option<String>,
    tints: Tints,
}

impl Screen {
    fn key(&mut self, key: KeyEvent) -> Option<Action> {
        self.notice = None;
        if self.palette.is_open() {
            return match self.palette.key(Key::from(key)) {
                Outcome::Typed => {
                    let query = self.palette.query().to_owned();
                    self.palette.search(&query);
                    None
                }
                Outcome::Chosen { target, .. } => self.act(target, None),
                Outcome::Closed | Outcome::Nothing => None,
            };
        }

        match self.keymap.press(&mut self.pending, Key::from(key), &[]) {
            Pressed::Command { command, count } => self.act(command, count),
            Pressed::Pending | Pressed::Nothing => None,
        }
    }

    fn act(&mut self, action: Action, count: Option<usize>) -> Option<Action> {
        match action {
            Action::List(command) => self.listing.repeated(command, count),
            Action::Palette => self.palette.open("command", frame::commands(&self.keymap)),
            Action::Quit => return Some(action),
        }

        None
    }

    fn mouse(&mut self, mouse: MouseEvent) {
        self.pending.clear();
        if self.palette.is_open() {
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollDown => self.listing.run(glean::command::Command::Next),
            MouseEventKind::ScrollUp => self.listing.run(glean::command::Command::Previous),
            _ => {}
        }
    }

    fn footer(&self) -> Footer {
        let footer = Footer {
            status: Line::raw(self.listing.status()),
            notice: self.notice.clone(),
            styles: self.tints.footer(),
            ..Footer::picking(&self.keymap, &self.pending, &[], &frame::HINTED)
        };

        self.palette.hinting(footer)
    }

    fn draw(&mut self, frame: &mut Frame) {
        self.listing.at(Timestamp::now());
        let [above, bottom] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
        frame.render_widget(&mut self.listing, above);
        frame.render_widget(&self.footer(), bottom);
        frame.render_widget(&self.palette, frame.area());
    }
}

fn config(arguments: &Arguments) -> Result<Config> {
    let file = config::Settings::of::<Config>("glean")?;
    let flags = config::Settings::serialized(&Config {
        diff: arguments.diff.clone(),
        ..arguments.config.clone()
    })?;

    Ok(file.over(flags).parse()?)
}
