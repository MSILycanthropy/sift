//! The Glean binary.

use std::process::ExitCode;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use clap::Parser;
use glean::config::Config;
use glean::frame::{self, Action};
use glean::github::{Client, Page};
use glean::model::{Counts, Filter, Repository, Standing};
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
    Listed(Filter, glean::github::Result<Page>),
    Stood(glean::github::Result<Vec<(String, Standing)>>),
    Settled(Filter),
    Counted(glean::github::Result<Counts>),
    Tick,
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
    if let Some(interval) = config.refreshes() {
        tick(sender.clone(), interval);
    }
    let mut loader = Loader { client, repository: repository.clone(), sender, flying: Vec::new() };
    loader.count();
    loader.load(filter);
    let mut listing = Listing::new(repository, filter, colors);
    listing.label(config.labels.unwrap_or_default());
    let mut screen = Screen {
        listing,
        palette: Picker::new(tints.picker()),
        keymap,
        pending: Pending::default(),
        notice: None,
        reloading: false,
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
        if handle(message, &mut screen, &mut loader) {
            return Ok(());
        }
        session.draw(|frame| screen.draw(frame))?;
    }
}

fn handle(message: Message, screen: &mut Screen, loader: &mut Loader) -> bool {
    match message {
        Message::Terminal(Event::Key(key)) => {
            let shown = screen.listing.filter();
            let asked = screen.key(key);
            let filter = screen.listing.filter();
            match asked {
                Some(Action::Quit) => return true,
                Some(Action::Reload) => {
                    loader.load(filter);
                    loader.count();
                    screen.reloading = true;
                    screen.notice = Some("reloading…".to_owned());
                }
                _ if filter != shown && !screen.listing.holds_nothing(filter) => {
                    loader.load(filter);
                }
                _ => {}
            }
        }
        Message::Terminal(Event::Mouse(mouse)) => screen.mouse(mouse),
        Message::Terminal(Event::Resize | Event::Paste(_)) => {}
        Message::Listed(filter, Ok(page)) => {
            screen.listing.sign(page.viewer);
            screen.listing.list(filter, page.pull_requests);
            if screen.reloading && filter == screen.listing.filter() {
                screen.reloading = false;
                screen.notice = Some("reloaded".to_owned());
            }
        }
        Message::Listed(filter, Err(error)) => {
            screen.reloading = false;
            if let Some(reason) = screen.listing.fail(filter, error.to_string()) {
                screen.notice = Some(reason);
            }
        }
        Message::Stood(Ok(standings)) => {
            for (id, standing) in standings {
                screen.listing.stand(&id, &standing);
            }
        }
        Message::Stood(Err(error)) | Message::Counted(Err(error)) => {
            screen.notice = Some(error.to_string());
        }
        Message::Settled(filter) => {
            loader.landed(filter);
            screen.listing.settle(filter);
        }
        Message::Tick => {
            loader.load(screen.listing.filter());
            loader.count();
        }
        Message::Counted(Ok(counts)) => screen.listing.count(counts),
    }

    false
}

/// What it takes to ask GitHub for something off the thread that draws and
/// hand the answer to the loop, and which filters are being asked for now, so
/// none is asked for twice at once.
struct Loader {
    client: Client,
    repository: Repository,
    sender: Sender<Message>,
    flying: Vec<Filter>,
}

impl Loader {
    fn load(&mut self, filter: Filter) {
        if self.flying.contains(&filter) {
            return;
        }
        self.flying.push(filter);
        let (client, repository, sender) =
            (self.client.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("list".to_owned())
            .spawn(move || {
                let listed = client.pull_requests(&repository, filter, None);
                let ids: Vec<String> = listed
                    .iter()
                    .flat_map(|page| &page.pull_requests)
                    .map(|pull_request| pull_request.id.clone())
                    .collect();
                if sender.send(Message::Listed(filter, listed)).is_err() {
                    return;
                }
                for answer in client.standings(&ids) {
                    if sender.send(Message::Stood(answer)).is_err() {
                        return;
                    }
                }
                let _ = sender.send(Message::Settled(filter));
            })
            .expect("the list thread cannot fail to start");
    }

    fn landed(&mut self, filter: Filter) {
        self.flying.retain(|flying| *flying != filter);
    }

    fn count(&self) {
        let (client, repository, sender) =
            (self.client.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("count".to_owned())
            .spawn(move || {
                let _ = sender.send(Message::Counted(client.counts(&repository)));
            })
            .expect("the count thread cannot fail to start");
    }
}

fn tick(sender: Sender<Message>, interval: Duration) {
    thread::Builder::new()
        .name("refresh".to_owned())
        .spawn(move || {
            loop {
                thread::sleep(interval);
                if sender.send(Message::Tick).is_err() {
                    return;
                }
            }
        })
        .expect("the refresh thread cannot fail to start");
}

/// Everything on screen: the list, the palette over it, the footer under it,
/// and the keys that reach them.
struct Screen {
    listing: Listing,
    palette: Picker<Action>,
    keymap: Keymap<Action>,
    pending: Pending,
    notice: Option<String>,
    reloading: bool,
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
            Action::Reload | Action::Quit => return Some(action),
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
