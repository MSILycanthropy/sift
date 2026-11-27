//! The Glean binary.

use std::process::ExitCode;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use clap::Parser;
use glean::checkout::{Changes, Checkout};
use glean::config::Config;
use glean::diff;
use glean::frame::{self, Action};
use glean::github::{Client, Page};
use glean::model::{Counts, Filter, PullRequest, Repository, Standing};
use glean::requests::{Request, Requests};
use glean::ui::{Asked, Colors, Listing, Reviewing};
use hints::Footer;
use host::{Event, Session};
use jiff::Timestamp;
use keys::{Key, Keymap, Pending, Pressed};
use picker::{Outcome, Picker};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use sift::git::Comparison;
use sift::syntax::Syntax;
use sift::theme::{Scheme, Theme, Tints};
use sift::ui::Presentation;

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
    Review(#[from] sift::ui::Error),
    #[error(transparent)]
    Syntax(#[from] sift::syntax::Error),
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
    Listed(Request, glean::github::Result<Page>),
    Stood(glean::github::Result<Vec<(String, Standing)>>),
    Settled(Filter),
    Counted(glean::github::Result<Counts>),
    Opened(Box<PullRequest>, std::result::Result<Changes, String>),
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
    let reviewing = diff::keymap()?.rebound(&config.keys)?;
    config.keys.unknown(keymap.names().chain(reviewing.names()))?;
    let directory = std::env::current_dir()?;
    let repository = match arguments.repository {
        Some(repository) => repository,
        None => Repository::of(&directory)?,
    };
    let checkout = Checkout::of(&directory, &repository).map_err(|error| error.to_string());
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
    let mut theme = match scheme {
        Scheme::Terminal => Theme::from_palette(session.palette()),
        Scheme::TokyoNight => Theme::default(),
    };
    if let Some(name) = config.diff.syntax_theme.as_deref().filter(|name| !name.is_empty()) {
        theme.syntax = Syntax::named(name)?;
    }
    if let Some(interval) = config.refreshes() {
        tick(sender.clone(), interval);
    }
    let requests = Requests::default();
    let mut loader = Loader { client, repository: repository.clone(), sender, requests };
    loader.count();
    loader.refresh(filter, 0);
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
        checkout,
        opening: None,
        reviewing: None,
        comparison: None,
        diff: Diff { keymap: reviewing, presentation: config.diff.presentation(), theme },
    };

    session.draw(|frame| screen.draw(frame))?;
    loop {
        let message = if screen.reviewing.is_none() && screen.listing.waiting() {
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
        if handle(message, &mut screen, &mut loader, &mut session)? {
            return Ok(());
        }
        session.draw(|frame| screen.draw(frame))?;
    }
}

fn handle(
    message: Message,
    screen: &mut Screen,
    loader: &mut Loader,
    session: &mut Session,
) -> Result<bool> {
    match message {
        Message::Terminal(Event::Key(key)) if screen.reviewing.is_some() => {
            return screen.review(key, session);
        }
        Message::Terminal(Event::Mouse(mouse)) if screen.reviewing.is_some() => {
            if let Some(reviewing) = &mut screen.reviewing {
                reviewing.mouse(mouse)?;
            }
        }
        Message::Opened(pull_request, opened) => screen.opened(*pull_request, opened)?,
        Message::Terminal(Event::Key(key)) => {
            let shown = screen.listing.filter();
            let asked = screen.key(key);
            let filter = screen.listing.filter();
            let listed = screen.listing.listed(filter);
            match asked {
                Some(Action::Quit) => return Ok(true),
                Some(Action::Open) => screen.open(loader),
                Some(Action::Reload) => {
                    loader.reload(filter, listed);
                    loader.count();
                    screen.reloading = true;
                    screen.notice = Some("reloading…".to_owned());
                }
                _ if filter != shown && !screen.listing.holds_nothing(filter) => {
                    loader.refresh(filter, listed);
                }
                _ => {}
            }
        }
        Message::Terminal(Event::Mouse(mouse)) => screen.mouse(mouse),
        Message::Terminal(Event::Resize | Event::Paste(_)) => {}
        Message::Listed(request, Ok(page)) => {
            let filter = request.filter;
            loader.requests.listed(filter, page.next.clone());
            screen.listing.sign(page.viewer);
            screen.listing.continues(filter, page.next.is_some());
            if request.after.is_some() {
                screen.listing.extend(filter, page.pull_requests);
            } else {
                screen.listing.list(filter, page.pull_requests);
                if screen.reloading && filter == screen.listing.filter() {
                    screen.reloading = false;
                    screen.notice = Some("reloaded".to_owned());
                }
            }
        }
        Message::Listed(request, Err(error)) => {
            screen.reloading = false;
            if let Some(reason) = screen.listing.fail(request.filter, error.to_string()) {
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
        Message::Counted(Ok(counts)) => screen.listing.count(counts),
        Message::Tick => {
            let filter = screen.listing.filter();
            loader.refresh(filter, screen.listing.listed(filter));
            loader.count();
        }
    }
    if screen.listing.wants_more() {
        loader.more(screen.listing.filter());
    }

    Ok(false)
}

/// What it takes to ask GitHub for something off the thread that draws and
/// hand the answer to the loop, and what is being asked for now.
struct Loader {
    client: Client,
    repository: Repository,
    sender: Sender<Message>,
    requests: Requests,
}

impl Loader {
    fn refresh(&mut self, filter: Filter, listed: usize) {
        if let Some(request) = self.requests.refresh(filter, listed) {
            self.send(request);
        }
    }

    fn reload(&mut self, filter: Filter, listed: usize) {
        if let Some(request) = self.requests.reload(filter, listed) {
            self.send(request);
        }
    }

    fn more(&mut self, filter: Filter) {
        if let Some(request) = self.requests.more(filter) {
            self.send(request);
        }
    }

    fn landed(&mut self, filter: Filter) {
        if let Some(request) = self.requests.landed(filter) {
            self.send(request);
        }
    }

    fn send(&self, request: Request) {
        let (client, repository, sender) =
            (self.client.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("list".to_owned())
            .spawn(move || {
                let filter = request.filter;
                let listed =
                    client.pull_requests(&repository, filter, request.rows, request.after.as_ref());
                let ids: Vec<String> = listed
                    .iter()
                    .flat_map(|page| &page.pull_requests)
                    .map(|pull_request| pull_request.id.clone())
                    .collect();
                if sender.send(Message::Listed(request, listed)).is_err() {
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

    fn open(&self, pull_request: PullRequest, checkout: Checkout) {
        let (client, repository, sender) =
            (self.client.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("open".to_owned())
            .spawn(move || {
                let opened = client
                    .fetch(checkout.root(), &repository, &pull_request)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        checkout.changes(&pull_request).map_err(|error| error.to_string())
                    });
                let _ = sender.send(Message::Opened(Box::new(pull_request), opened));
            })
            .expect("the open thread cannot fail to start");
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

/// What every diff Glean opens is drawn with.
struct Diff {
    keymap: Keymap<diff::Action>,
    presentation: Presentation,
    theme: Theme,
}

/// Everything on screen: the list, the palette over it, the footer under it,
/// and the keys that reach them, and over all of that the diff of a pull
/// request while one is open.
struct Screen {
    listing: Listing,
    palette: Picker<Action>,
    keymap: Keymap<Action>,
    pending: Pending,
    notice: Option<String>,
    reloading: bool,
    tints: Tints,
    checkout: std::result::Result<Checkout, String>,
    opening: Option<String>,
    reviewing: Option<Reviewing>,
    comparison: Option<Comparison>,
    diff: Diff,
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
            Action::Browse => self.browse(),
            Action::Open | Action::Reload | Action::Quit => return Some(action),
        }

        None
    }

    fn browse(&mut self) {
        let Some(pull_request) = self.listing.selected() else {
            return;
        };
        self.notice = Some(match open::that_detached(&pull_request.url) {
            Ok(()) => format!("opened #{} in the browser", pull_request.number),
            Err(error) => format!("could not open the browser: {error}"),
        });
    }

    fn open(&mut self, loader: &Loader) {
        let Some(pull_request) = self.listing.selected().cloned() else {
            return;
        };
        match &self.checkout {
            Ok(checkout) => {
                self.notice = Some(format!("fetching #{}…", pull_request.number));
                self.opening = Some(pull_request.id.clone());
                loader.open(pull_request, checkout.clone());
            }
            Err(reason) => self.notice = Some(reason.clone()),
        }
    }

    fn opened(
        &mut self,
        pull_request: PullRequest,
        opened: std::result::Result<Changes, String>,
    ) -> Result<()> {
        if self.opening.as_deref() != Some(pull_request.id.as_str()) {
            return Ok(());
        }
        self.opening = None;
        match opened {
            Ok(changes) => {
                self.notice = None;
                self.comparison = Some(changes.comparison.clone());
                self.reviewing = Some(Reviewing::new(
                    pull_request,
                    changes,
                    self.diff.presentation,
                    self.diff.theme.clone(),
                    self.diff.keymap.clone(),
                )?);
            }
            Err(reason) => self.notice = Some(reason),
        }

        Ok(())
    }

    fn review(&mut self, key: KeyEvent, session: &mut Session) -> Result<bool> {
        let Some(reviewing) = &mut self.reviewing else {
            return Ok(false);
        };
        match reviewing.key(Key::from(key))? {
            Asked::Nothing => {}
            Asked::Back => self.reviewing = None,
            Asked::Quit => return Ok(true),
            Asked::Browse => {
                let opened = open::that_detached(&reviewing.pull_request().url);
                reviewing.notify(match opened {
                    Ok(()) => "opened in the browser".to_owned(),
                    Err(error) => format!("could not open the browser: {error}"),
                });
            }
            Asked::Copy(text) => reviewing.notify(match session.copy(&text) {
                Ok(()) => format!("copied {text}"),
                Err(error) => error.to_string(),
            }),
            Asked::Peek { path, line } => {
                let read = match (&self.checkout, &self.comparison) {
                    (Ok(checkout), Some(comparison)) => {
                        checkout.file(comparison, &path).map_err(|error| error.to_string())
                    }
                    _ => Err("the clone this diff was read from is gone".to_owned()),
                };
                match read {
                    Ok(content) => reviewing.peek(path, &content, line)?,
                    Err(reason) => reviewing.notify(reason),
                }
            }
        }

        Ok(false)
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
        if let Some(reviewing) = &mut self.reviewing {
            frame.render_widget(reviewing, frame.area());
            return;
        }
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
