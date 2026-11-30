//! The Glean binary.

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use clap::Parser;
use glean::checkout::{Changes, Checkout};
use glean::config::Config;
use glean::diff;
use glean::forge::{Feature, Features, Forge, Page};
use glean::frame::{self, Action};
use glean::model::{
    Activity, Artifact, Commit, Counts, Details, Filter, MergeMethod, PullRequest, Remote,
    Repository, Standing, State, Verdict,
};
use glean::page;
use glean::requests::{Request, Requests};
use glean::ui::{
    Asked, Checks, Colors, Commits, Composer, Conversation, Heading, Keys, Landing, Listing, Own,
    Reviewing, Subject, Tab, Wanted, Written,
};
use hints::Footer;
use host::{Event, Session};
use jiff::Timestamp;
use keys::{Key, Keymap, Pending, Pressed, Rebindings};
use picker::{Entry, Outcome, Picker};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout};
use ratatui::text::Line;
use settings::{Change, Tab as Pane, Values};
use sift::diff::Side;
use sift::git::Comparison;
use sift::syntax::Syntax;
use sift::theme::{Scheme, Theme, Tints};
use sift::ui::Presentation;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Model(#[from] glean::model::Error),
    #[error(transparent)]
    Forge(#[from] glean::forge::Error),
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
#[command(version, about = "Pull requests for the repository you're in.")]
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

/// Something to say or settle on a pull request, on its way to GitHub.
enum Write {
    Comment(String),
    Reply { thread: String, body: String },
    Resolve { thread: String, resolved: bool },
    Thread { path: PathBuf, side: Side, lines: RangeInclusive<usize>, body: String, pending: bool },
    Review { pending: Option<String>, verdict: Verdict, body: String },
    Discard { review: String },
    Delete { comment: String, threaded: bool },
    Edit { comment: String, threaded: bool, body: String },
    Merge(MergeMethod, bool),
    Automerge(Option<MergeMethod>),
    Close(bool),
    Draft(bool),
    Rerun { run: String, failed: bool },
}

/// What follows a write once GitHub has answered: taking a thread back to
/// where it stood if it was refused, or asking for the list again if it
/// landed.
enum After {
    Nothing,
    Undo(String, bool),
    Relist,
}

/// What a row of the review picker does: submit with a verdict, ask before
/// discarding, do what was asked about, or nothing.
enum Choice {
    Submit(Verdict),
    Discard,
    Close,
    Do(Write),
    Nothing,
}

/// Everything the loop wakes for.
enum Message {
    Terminal(Event),
    Listed(Request, glean::forge::Result<Page>),
    Stood(glean::forge::Result<Vec<(String, Standing)>>),
    Settled(Filter),
    Counted(glean::forge::Result<Counts>),
    Detailed(String, glean::forge::Result<Details>),
    Opened(Box<PullRequest>, std::result::Result<Changes, String>),
    Inspected(String, usize, std::result::Result<Changes, String>),
    Logged(String, String, std::result::Result<String, String>),
    Collected(String, String, std::result::Result<Vec<Artifact>, String>),
    Viewed(String, std::result::Result<Vec<PathBuf>, String>),
    Marked { id: String, path: PathBuf, viewed: bool, refused: Option<String> },
    Wrote { id: String, done: &'static str, refused: Option<String>, after: After },
    Tick,
}

impl From<Event> for Message {
    fn from(event: Event) -> Self {
        Self::Terminal(event)
    }
}

fn list(arguments: Arguments) -> Result<()> {
    let flags = Config { diff: arguments.diff.clone(), ..arguments.config.clone() };
    let config = config(&flags)?;
    let bases = Keymaps { list: frame::keymap()?, page: page::keymap()?, diff: diff::keymap()? };
    bases.bound(&config.keys, &Features::all())?;
    let directory = std::env::current_dir()?;
    let remote = match arguments.repository {
        Some(repository) => Remote::on_github(repository),
        None => Remote::of(&directory)?,
    };
    let forge = glean::forge::connect(&remote, &config.forges)?;
    let repository = remote.repository;
    let checkout = Checkout::of(&directory, &repository).map_err(|error| error.to_string());
    let features = forge.features();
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
    let Keymaps { list: keymap, page: paging, diff: reviewing } =
        bases.bound(&config.keys, &features)?;
    let mut loader = Loader { forge, repository: repository.clone(), sender, requests };
    loader.count();
    let mut listing = Listing::new(repository.clone(), filter, colors);
    listing.offer(features.filters());
    let filter = listing.filter();
    listing.label(config.labels.unwrap_or_default());
    loader.refresh(filter, 0);
    let mut screen = Screen {
        listing,
        palette: Picker::new(tints.picker()),
        keymap,
        pending: Pending::default(),
        notice: None,
        reloading: false,
        tints,
        checkout,
        repository,
        features,
        colors,
        viewer: None,
        paging,
        page: None,
        tab: Tab::Conversation,
        commit: None,
        opening: None,
        reviewing: None,
        comparison: None,
        viewed: None,
        composer: None,
        shelved: None,
        choosing: Picker::new(tints.picker()),
        diff: Diff { keymap: reviewing, presentation: config.diff.presentation(), theme },
        bases,
        flags,
        settings: None,
    };

    session.draw(|frame| screen.draw(frame))?;
    loop {
        let message = if screen.waiting() {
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
        if route(message, &mut screen, &mut loader, &mut session)? {
            return Ok(());
        }
        session.draw(|frame| screen.draw(frame))?;
    }
}

fn route(
    message: Message,
    screen: &mut Screen,
    loader: &mut Loader,
    session: &mut Session,
) -> Result<bool> {
    match message {
        Message::Terminal(event @ (Event::Key(_) | Event::Mouse(_)))
            if screen.settings.is_some() =>
        {
            screen.set(&event)?;

            Ok(false)
        }
        Message::Terminal(Event::Key(key))
            if screen.inspecting() && screen.composer.is_none() && !screen.choosing.is_open() =>
        {
            screen.inspect(key, session, loader)
        }
        message => handle(message, screen, loader, session),
    }
}

fn handle(
    message: Message,
    screen: &mut Screen,
    loader: &mut Loader,
    session: &mut Session,
) -> Result<bool> {
    match message {
        Message::Terminal(Event::Key(key)) if screen.composer.is_some() => {
            screen.compose(Key::from(key), loader);
        }
        Message::Terminal(Event::Key(key)) if screen.choosing.is_open() => {
            screen.choose(Key::from(key), loader);
        }
        Message::Terminal(Event::Paste(text)) => screen.paste(&text),
        Message::Wrote { id, done, refused, after } => {
            screen.wrote(&id, done, refused, after, loader);
        }
        Message::Terminal(Event::Key(key)) if screen.reviewing() => {
            return screen.review(key, session, loader);
        }
        Message::Terminal(Event::Key(key)) if screen.page.is_some() => {
            return Ok(screen.paged(key, session, loader));
        }
        Message::Terminal(Event::Mouse(mouse)) => screen.moused(mouse, loader)?,
        Message::Detailed(id, detailed) => screen.detailed(&id, detailed)?,
        Message::Opened(pull_request, opened) => screen.opened(*pull_request, opened)?,
        Message::Inspected(id, index, inspected) => screen.inspected(&id, index, inspected)?,
        Message::Logged(id, job, read) => screen.logged(&id, &job, read),
        Message::Collected(id, run, listed) => screen.collected(&id, &run, listed),
        Message::Viewed(id, viewed) => screen.viewed(id, viewed),
        Message::Marked { id, path, viewed, refused } => {
            if let Some(reviewing) =
                screen.reviewing.as_mut().filter(|read| read.pull_request().id == id)
            {
                reviewing.marked(&path, viewed, refused);
            }
        }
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
        Message::Terminal(Event::Resize) => {}
        Message::Listed(request, Ok(page)) => {
            let filter = request.filter;
            loader.requests.listed(filter, page.next.clone());
            screen.viewer = Some(page.viewer.clone());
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

/// What it takes to ask the forge for something off the thread that draws and
/// hand the answer to the loop, and what is being asked for now.
struct Loader {
    forge: Arc<dyn Forge>,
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
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("list".to_owned())
            .spawn(move || {
                let filter = request.filter;
                let listed =
                    client.pull_requests(&repository, filter, request.rows, request.after.as_ref());
                let found: Vec<PullRequest> =
                    listed.iter().flat_map(|page| page.pull_requests.clone()).collect();
                if sender.send(Message::Listed(request, listed)).is_err() {
                    return;
                }
                for answer in client.standings(&repository, &found) {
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
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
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

    fn inspect(&self, pull_request: PullRequest, checkout: Checkout, index: usize, commit: String) {
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        thread::Builder::new()
            .name("inspect".to_owned())
            .spawn(move || {
                let inspected = client
                    .fetch(checkout.root(), &repository, &pull_request)
                    .map_err(|error| error.to_string())
                    .and_then(|()| checkout.commit(&commit).map_err(|error| error.to_string()));
                let _ = sender.send(Message::Inspected(pull_request.id, index, inspected));
            })
            .expect("the inspect thread cannot fail to start");
    }

    fn log(&self, pull_request: &PullRequest, job: String) {
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        let id = pull_request.id.clone();
        thread::Builder::new()
            .name("log".to_owned())
            .spawn(move || {
                let read = client.log(&repository, &job).map_err(|error| error.to_string());
                let _ = sender.send(Message::Logged(id, job, read));
            })
            .expect("the log thread cannot fail to start");
    }

    fn artifacts(&self, pull_request: &PullRequest, run: String) {
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        let id = pull_request.id.clone();
        thread::Builder::new()
            .name("artifacts".to_owned())
            .spawn(move || {
                let listed = client.artifacts(&repository, &run).map_err(|error| error.to_string());
                let _ = sender.send(Message::Collected(id, run, listed));
            })
            .expect("the artifacts thread cannot fail to start");
    }

    fn detail(&self, pull_request: &PullRequest) {
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        let (id, number) = (pull_request.id.clone(), pull_request.number);
        thread::Builder::new()
            .name("detail".to_owned())
            .spawn(move || {
                let _ = sender.send(Message::Detailed(id, client.details(&repository, number)));
            })
            .expect("the detail thread cannot fail to start");
    }

    fn viewed(&self, pull_request: &PullRequest) {
        if !self.forge.features().has(Feature::ViewedFiles) {
            let _ = self.sender.send(Message::Viewed(pull_request.id.clone(), Ok(Vec::new())));
            return;
        }
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
        let (id, number) = (pull_request.id.clone(), pull_request.number);
        thread::Builder::new()
            .name("viewed".to_owned())
            .spawn(move || {
                let viewed = client.viewed(&repository, number).map_err(|error| error.to_string());
                let _ = sender.send(Message::Viewed(id, viewed));
            })
            .expect("the viewed thread cannot fail to start");
    }

    fn mark(&self, pull_request: PullRequest, path: PathBuf, viewed: bool) {
        if !self.forge.features().has(Feature::ViewedFiles) {
            let marked = Message::Marked { id: pull_request.id, path, viewed, refused: None };
            let _ = self.sender.send(marked);
            return;
        }
        let (client, sender) = (self.forge.clone(), self.sender.clone());
        thread::Builder::new()
            .name("mark".to_owned())
            .spawn(move || {
                let refused = client.mark(&pull_request, &path, viewed).err().map(|error| {
                    let marking = if viewed { "mark" } else { "unmark" };
                    format!("could not {marking} {}: {error}", path.display())
                });
                let _ = sender.send(Message::Marked { id: pull_request.id, path, viewed, refused });
            })
            .expect("the mark thread cannot fail to start");
    }

    fn write(&self, pull_request: PullRequest, write: Write) {
        let (client, sender) = (self.forge.clone(), self.sender.clone());
        let repository = self.repository.clone();
        let after = match &write {
            Write::Resolve { thread, resolved } => After::Undo(thread.clone(), !resolved),
            Write::Merge(..) | Write::Close(_) | Write::Draft(_) => After::Relist,
            _ => After::Nothing,
        };
        thread::Builder::new()
            .name("write".to_owned())
            .spawn(move || {
                let (done, written) = match &write {
                    Write::Comment(body) => ("commented", client.comment(&pull_request, body)),
                    Write::Reply { thread, body } => ("replied", client.reply(thread, body)),
                    Write::Resolve { thread, resolved: true } => {
                        ("resolved the thread", client.resolve(thread, true))
                    }
                    Write::Resolve { thread, resolved: false } => {
                        ("opened the thread again", client.resolve(thread, false))
                    }
                    Write::Thread { path, side, lines, body, pending } => (
                        if *pending { "added to your pending review" } else { "commented" },
                        client.thread(&pull_request, path, *side, lines, body, *pending),
                    ),
                    Write::Review { pending, verdict, body } => (
                        "review submitted",
                        client.review(&pull_request, pending.as_deref(), *verdict, body),
                    ),
                    Write::Discard { review } => ("review discarded", client.discard(review)),
                    Write::Delete { comment, threaded } => {
                        ("comment deleted", client.delete(comment, *threaded))
                    }
                    Write::Edit { comment, threaded, body } => {
                        ("comment edited", client.edit(comment, *threaded, body))
                    }
                    Write::Merge(method, bypass) => {
                        ("merged", client.merge(&pull_request, *method, *bypass))
                    }
                    Write::Automerge(Some(method)) => {
                        ("auto-merge is on", client.automerge(&pull_request, Some(*method)))
                    }
                    Write::Automerge(None) => {
                        ("auto-merge is off", client.automerge(&pull_request, None))
                    }
                    Write::Close(true) => ("closed", client.close(&pull_request, true)),
                    Write::Close(false) => ("reopened", client.close(&pull_request, false)),
                    Write::Draft(true) => ("converted to draft", client.draft(&pull_request, true)),
                    Write::Draft(false) => ("ready for review", client.draft(&pull_request, false)),
                    Write::Rerun { run, failed: true } => {
                        ("running the failed jobs again", client.rerun(&repository, run, true))
                    }
                    Write::Rerun { run, failed: false } => {
                        ("running every job again", client.rerun(&repository, run, false))
                    }
                };
                let refused = written.err().map(|error| error.to_string());
                let _ = sender.send(Message::Wrote { id: pull_request.id, done, refused, after });
            })
            .expect("the write thread cannot fail to start");
    }

    fn count(&self) {
        let (client, repository, sender) =
            (self.forge.clone(), self.repository.clone(), self.sender.clone());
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

/// One pull request's page on screen: its conversation, the palette over it,
/// and the keys pressed so far.
struct Viewing {
    conversation: Conversation,
    commits: Commits,
    checks: Checks,
    palette: Picker<page::Action>,
    pending: Pending,
    notice: Option<String>,
}

/// The keys of each of Glean's screens: the list, a pull request's page, and
/// its diff.
struct Keymaps {
    list: Keymap<Action>,
    page: Keymap<page::Action>,
    diff: Keymap<diff::Action>,
}

impl Keymaps {
    fn bound(&self, keys: &Rebindings, features: &Features) -> keys::Result<Self> {
        let list = frame::rebound(&self.list, keys)?;
        let page = self.page.clone().rebound(keys)?;
        let diff = self.diff.clone().rebound(keys)?;
        keys.unknown(list.names().chain(page.names()).chain(diff.names()))?;

        Ok(self::Keymaps {
            list: list.retain(|binding| features.binds(binding.name)),
            page: page.retain(|binding| features.binds(binding.name)),
            diff: diff.retain(|binding| features.binds(binding.name)),
        })
    }
}

/// The settings page while it is open, and the settings last applied to the
/// screens under it.
struct Settings {
    page: settings::Page<()>,
    applied: Config,
}

/// One commit's diff on screen: which commit of the pull request it is, and
/// what it is compared against.
struct Inspecting {
    index: usize,
    reviewing: Reviewing,
    comparison: Comparison,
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
    repository: Repository,
    features: Features,
    colors: Colors,
    viewer: Option<String>,
    paging: Keymap<page::Action>,
    page: Option<Viewing>,
    tab: Tab,
    commit: Option<Inspecting>,
    opening: Option<String>,
    reviewing: Option<Reviewing>,
    comparison: Option<Comparison>,
    viewed: Option<(String, std::result::Result<Vec<PathBuf>, String>)>,
    composer: Option<Composer>,
    shelved: Option<Composer>,
    choosing: Picker<Choice>,
    diff: Diff,
    bases: Keymaps,
    flags: Config,
    settings: Option<Settings>,
}

impl Screen {
    fn moused(&mut self, mouse: MouseEvent, loader: &mut Loader) -> Result<()> {
        if self.inspecting() || self.reviewing() {
            let asked = match (&mut self.commit, &mut self.reviewing) {
                (Some(open), _) if self.tab == Tab::Commits => open.reviewing.mouse(mouse)?,
                (_, Some(reviewing)) => reviewing.mouse(mouse)?,
                _ => Asked::Nothing,
            };
            match asked {
                Asked::Show(tab) => self.show(tab, loader),
                Asked::Approve => self.write_on(Subject::Review(Verdict::Approve)),
                _ => {}
            }
            return Ok(());
        }
        if let Some(page) = &mut self.page {
            let listing = self.tab == Tab::Commits;
            let checking = self.tab == Tab::Checks;
            let mut shown = None;
            let mut pressed = None;
            let mut clicked = None;
            match mouse.kind {
                MouseEventKind::ScrollDown if checking => {
                    page.checks.wheel(mouse.column, mouse.row, true);
                }
                MouseEventKind::ScrollUp if checking => {
                    page.checks.wheel(mouse.column, mouse.row, false);
                }
                MouseEventKind::Down(MouseButton::Left) if checking => {
                    shown = page.checks.tab_at(mouse.column, mouse.row);
                    clicked = page.checks.click(mouse.column, mouse.row);
                }
                MouseEventKind::ScrollDown if listing => page.commits.run(page::Action::Next),
                MouseEventKind::ScrollUp if listing => page.commits.run(page::Action::Previous),
                MouseEventKind::Down(MouseButton::Left) if listing => {
                    shown = page.commits.tab_at(mouse.column, mouse.row);
                    page.commits.click(mouse.column, mouse.row);
                }
                MouseEventKind::Moved if checking => page.checks.hover(mouse.column, mouse.row),
                MouseEventKind::Moved => page.conversation.hover(mouse.column, mouse.row),
                MouseEventKind::ScrollDown => page.conversation.run(page::Action::Next),
                MouseEventKind::ScrollUp => page.conversation.run(page::Action::Previous),
                MouseEventKind::Down(MouseButton::Left) => {
                    shown = page.conversation.tab_at(mouse.column, mouse.row);
                    pressed = page.conversation.click(mouse.column, mouse.row);
                }
                _ => {}
            }
            if let Some(tab) = shown.filter(|tab| *tab != self.tab) {
                self.show(tab, loader);
            }
            self.want(clicked, loader);
            self.collect(loader);
            self.acted(pressed, None, loader);
            return Ok(());
        }
        let shown = self.listing.filter();
        self.mouse(mouse);
        let filter = self.listing.filter();
        if filter != shown && !self.listing.holds_nothing(filter) {
            loader.refresh(filter, self.listing.listed(filter));
        }

        Ok(())
    }

    fn pull_request(&self) -> Option<PullRequest> {
        self.page.as_ref().map(|page| page.conversation.pull_request().clone())
    }

    fn tell(&mut self, notice: String) {
        if let Some(open) = self.commit.as_mut().filter(|_| self.tab == Tab::Commits) {
            open.reviewing.notify(notice);
        } else if let Some(reviewing) = self.reviewing.as_mut().filter(|_| self.tab == Tab::Files) {
            reviewing.notify(notice);
        } else if let Some(page) = &mut self.page {
            page.notice = Some(notice);
        }
    }

    fn set(&mut self, event: &Event) -> Result<()> {
        let change = self.settings.as_mut().and_then(|open| match event {
            Event::Key(key) => open.page.key(Key::from(*key)),
            Event::Mouse(mouse) => open.page.mouse(*mouse),
            _ => None,
        });
        match change {
            Some(change) => self.changed(change),
            None => Ok(()),
        }
    }

    fn paste(&mut self, text: &str) {
        if let Some(composer) = &mut self.composer {
            composer.paste(text);
        } else if self.choosing.is_open() {
            searched(&mut self.choosing, text);
        } else if let Some(open) = self.commit.as_mut().filter(|_| self.tab == Tab::Commits) {
            open.reviewing.paste(text);
        } else if let Some(reviewing) = self.reviewing.as_mut().filter(|_| self.tab == Tab::Files) {
            reviewing.paste(text);
        } else if let Some(page) = &mut self.page {
            searched(&mut page.palette, text);
        } else {
            searched(&mut self.palette, text);
        }
    }

    fn configure(&mut self, showing: Pane) {
        match self.configuring(showing) {
            Ok(open) => self.settings = Some(open),
            Err(error) if self.page.is_some() => self.tell(error.to_string()),
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    fn configuring(&self, showing: Pane) -> Result<Settings> {
        let applied = config(&self.flags)?;
        let Keymaps { list, page, diff } =
            self.bases.bound(&Rebindings::default(), &self.features)?;
        let keymap = if self.reviewing() || self.inspecting() {
            diff.map(|_| ())
        } else if self.page.is_some() {
            page.map(|_| ())
        } else {
            list.map(|_| ())
        };
        let mut page = settings::Page::new(
            glean::config::sections(),
            values(&self.flags)?,
            keymap,
            applied.keys.clone(),
            self.tints.page(),
        );
        page.show(showing);

        Ok(Settings { page, applied })
    }

    fn changed(&mut self, change: Change) -> Result<()> {
        let Some(mut open) = self.settings.take() else {
            return Ok(());
        };
        match change {
            Change::Closed => return Ok(()),
            Change::Setting { path, value } => match written(&path, value.as_ref()) {
                Ok(()) => self.apply(&mut open)?,
                Err(error) => open.page.notify(error.to_string()),
            },
            Change::Keys(keys) => match self.bases.bound(&keys, &self.features) {
                Ok(bound) => {
                    self.rebind(bound);
                    if let Err(error) = rebound(&open.applied.keys, &keys) {
                        open.page.notify(error.to_string());
                    }
                    open.applied.keys = keys;
                }
                Err(error) => open.page.refuse(error.to_string()),
            },
        }
        self.settings = Some(open);

        Ok(())
    }

    fn apply(&mut self, open: &mut Settings) -> Result<()> {
        let fresh = match config(&self.flags) {
            Ok(fresh) => fresh,
            Err(error) => {
                open.page.notify(error.to_string());
                return Ok(());
            }
        };
        let presentation = fresh.diff.presentation();
        self.listing.label(fresh.labels.unwrap_or_default());
        self.diff.presentation = presentation;
        if let Some(reviewing) = &mut self.reviewing {
            reviewing.present(presentation)?;
        }
        if let Some(open) = &mut self.commit {
            open.reviewing.present(presentation)?;
        }
        if let Some(page) = &mut self.page {
            page.conversation.present(presentation);
        }
        let later = |config: &Config| {
            (config.filter, config.refresh, config.diff.theme, config.diff.syntax_theme.clone())
        };
        if later(&fresh) != later(&open.applied) {
            open.page.notify("this one takes effect the next time Glean starts");
        }
        open.applied = fresh;
        open.page.update(values(&self.flags)?);

        Ok(())
    }

    fn rebind(&mut self, bound: Keymaps) {
        self.pending.clear();
        self.keymap = bound.list;
        self.paging = bound.page;
        self.diff.keymap = bound.diff.clone();
        if let Some(open) = &mut self.commit {
            let reading =
                bound.diff.clone().retain(|binding| !diff::WRITING.contains(&binding.name));
            open.reviewing.rebind(reading);
        }
        if let Some(reviewing) = &mut self.reviewing {
            reviewing.rebind(bound.diff);
        }
        let labels = self.labels();
        if let Some(page) = &mut self.page {
            page.pending.clear();
            page.conversation.label(labels);
        }
    }

    fn labels(&self) -> Keys {
        Keys {
            reply: page::key(&self.paging, "reply"),
            resolve: page::key(&self.paging, "resolve-thread"),
            merge: page::key(&self.paging, "merge"),
            bypass: page::key(&self.paging, "bypass-rules"),
        }
    }

    fn write_on(&mut self, subject: Subject) {
        let shelved = self.shelved.take().filter(|shelved| *shelved.subject() == subject);
        self.composer = Some(shelved.unwrap_or_else(|| {
            Composer::new(subject, self.colors, self.diff.theme.syntax.clone())
        }));
    }

    fn amend(&mut self, own: Own) {
        let subject = Subject::Edit { comment: own.id, threaded: own.threaded };
        let shelved = self.shelved.take().filter(|shelved| *shelved.subject() == subject);
        self.composer = Some(shelved.unwrap_or_else(|| {
            Composer::new(subject, self.colors, self.diff.theme.syntax.clone()).holding(&own.body)
        }));
    }

    fn remove(&mut self, own: Own) {
        let write = Write::Delete { comment: own.id, threaded: own.threaded };
        self.confirm("delete", "Yes, delete the comment", write);
    }

    fn compose(&mut self, key: Key, loader: &Loader) {
        let Some(composer) = &mut self.composer else {
            return;
        };
        let body = match composer.key(key) {
            Written::Nothing => return,
            Written::Cancelled => {
                self.shelved = self.composer.take();
                return;
            }
            Written::Sent(body) => body,
        };
        let pending = self.page.as_ref().and_then(|page| page.conversation.pending());
        let write = match composer.subject().clone() {
            Subject::PullRequest => Write::Comment(body),
            Subject::Thread { id, .. } => Write::Reply { thread: id, body },
            Subject::Lines { path, side, lines } => {
                Write::Thread { path, side, lines, body, pending: pending.is_some() }
            }
            Subject::Review(verdict) => {
                Write::Review { pending: pending.map(str::to_owned), verdict, body }
            }
            Subject::Edit { comment, threaded } => Write::Edit { comment, threaded, body },
        };
        if let Some(pull_request) = self.pull_request() {
            loader.write(pull_request, write);
        }
    }

    fn submit(&mut self) {
        let Some(page) = &self.page else {
            return;
        };
        let mut entries = vec![Entry::new(Choice::Submit(Verdict::Approve), "Approve")];
        if self.features.has(Feature::RequestChanges) {
            let ask = Choice::Submit(Verdict::RequestChanges);
            entries.push(Entry::new(ask, "Request changes"));
        }
        if page.conversation.pending().is_some() {
            let submit = "Submit pending review as a comment";
            entries.push(Entry::new(Choice::Submit(Verdict::Comment), submit));
            let label = match page.conversation.pending_comments() {
                1 => "Discard pending review and its 1 comment".to_owned(),
                comments => format!("Discard pending review and its {comments} comments"),
            };
            entries.push(Entry::new(Choice::Discard, label));
        }
        self.choosing.open("review", entries);
    }

    fn confirm(&mut self, title: &'static str, doing: &'static str, write: Write) {
        let entries =
            vec![Entry::new(Choice::Nothing, "No, keep it"), Entry::new(Choice::Do(write), doing)];
        self.choosing.open(title, entries);
    }

    fn choose(&mut self, key: Key, loader: &Loader) {
        let chosen = match self.choosing.key(key) {
            Outcome::Typed => {
                let query = self.choosing.query().to_owned();
                self.choosing.search(&query);
                return;
            }
            Outcome::Chosen { target, .. } => target,
            Outcome::Closed | Outcome::Nothing => return,
        };
        match chosen {
            Choice::Submit(verdict) => self.write_on(Subject::Review(verdict)),
            Choice::Discard => {
                let pending = self.page.as_ref().and_then(|page| page.conversation.pending());
                if let Some(review) = pending.map(str::to_owned) {
                    self.confirm("discard", "Yes, discard it", Write::Discard { review });
                }
            }
            Choice::Close => self.confirm("close", "Yes, close it", Write::Close(true)),
            Choice::Do(write) => {
                if let Some(pull_request) = self.pull_request() {
                    loader.write(pull_request, write);
                }
            }
            Choice::Nothing => {}
        }
    }

    fn settle(&mut self, thread: &str, resolved: bool) {
        let Some(page) = &mut self.page else {
            return;
        };
        page.conversation.resolve(thread, resolved);
        let Some(reviewing) = &mut self.reviewing else {
            return;
        };
        let discussed =
            reviewing.discuss(&page.conversation.reading(), page.conversation.threads());
        if let Err(error) = discussed {
            self.tell(error.to_string());
        }
    }

    fn resolve(&mut self, thread: String, resolved: bool, loader: &Loader) {
        self.settle(&thread, resolved);
        if let Some(pull_request) = self.pull_request() {
            loader.write(pull_request, Write::Resolve { thread, resolved });
        }
    }

    fn wrote(
        &mut self,
        id: &str,
        done: &'static str,
        refused: Option<String>,
        after: After,
        loader: &mut Loader,
    ) {
        let Some(pull_request) = self.pull_request().filter(|shown| shown.id == id) else {
            return;
        };
        if let Some(reason) = refused {
            if let After::Undo(thread, resolved) = after {
                self.settle(&thread, resolved);
            }
            if let Some(composer) = &mut self.composer {
                composer.refuse();
            }
            self.tell(reason);
            return;
        }
        if self.composer.as_ref().is_some_and(Composer::is_sending) {
            self.composer = None;
        }
        self.tell(done.to_owned());
        loader.detail(&pull_request);
        if matches!(after, After::Relist) {
            let filter = self.listing.filter();
            loader.reload(filter, self.listing.listed(filter));
            loader.count();
        }
    }

    fn land(&mut self) {
        let Some(page) = &mut self.page else {
            return;
        };
        let details = page.conversation.details();
        let pull_request = page.conversation.pull_request();
        let named = |method: MergeMethod| match method {
            MergeMethod::Merge => "a merge commit",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let (landing, mergeable) = (page.conversation.landing_as(), page.conversation.mergeable());
        let mut entries = Vec::new();
        match pull_request.state {
            State::Merged => {
                page.notice = Some("this pull request is already merged".to_owned());
                return;
            }
            State::Closed if !self.features.has(Feature::Reopen) => {
                page.notice = Some("a closed pull request stays closed here".to_owned());
                return;
            }
            State::Closed => {
                entries.push(Entry::new(Choice::Do(Write::Close(false)), "Reopen pull request"));
            }
            State::Draft => {
                entries.push(Entry::new(Choice::Do(Write::Draft(false)), "Ready for review"));
            }
            State::Open => {
                let now = match landing {
                    Landing::Bypass => "Bypass rules and merge",
                    _ => "Merge now",
                };
                let methods = details.merge_methods.iter().copied();
                let merges = methods.clone().filter(|_| mergeable).map(|method| {
                    let label = format!("{now}: {}", named(method));
                    Entry::new(Choice::Do(Write::Merge(method, landing == Landing::Bypass)), label)
                });
                let queues: Vec<_> = if details.auto_merge.is_some() {
                    vec![Entry::new(Choice::Do(Write::Automerge(None)), "Turn auto-merge off")]
                } else {
                    methods
                        .filter(|_| details.auto_merge_allowed)
                        .map(|method| {
                            let label = format!("Auto-merge when ready: {}", named(method));
                            Entry::new(Choice::Do(Write::Automerge(Some(method))), label)
                        })
                        .collect()
                };
                if landing == Landing::Unqueue {
                    entries.extend(queues);
                    entries.extend(merges);
                } else {
                    entries.extend(merges);
                    entries.extend(queues);
                }
                if self.features.has(Feature::Drafts) {
                    let draft = Choice::Do(Write::Draft(true));
                    entries.push(Entry::new(draft, "Convert to draft"));
                }
            }
        }
        if matches!(pull_request.state, State::Open | State::Draft) {
            entries.push(Entry::new(Choice::Close, "Close pull request"));
        }
        self.choosing.open("merge", entries);
    }

    fn reviewing(&self) -> bool {
        self.tab == Tab::Files && self.reviewing.is_some()
    }

    fn inspecting(&self) -> bool {
        self.tab == Tab::Commits && self.commit.is_some()
    }

    fn leave(&mut self) {
        self.page = None;
        self.reviewing = None;
        self.commit = None;
        self.tab = Tab::Conversation;
    }

    fn show(&mut self, tab: Tab, loader: &Loader) {
        match tab {
            Tab::Files => self.files(loader),
            Tab::Conversation | Tab::Commits | Tab::Checks => self.tab = tab,
        }
        self.collect(loader);
    }

    fn waiting(&self) -> bool {
        if self.reviewing() || self.inspecting() {
            return false;
        }
        match &self.page {
            Some(page) => page.conversation.waiting(),
            None => self.listing.waiting(),
        }
    }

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
            Action::Settings => self.configure(Pane::Settings),
            Action::Keys => self.configure(Pane::Keys),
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
        loader.detail(&pull_request);
        let mut conversation =
            Conversation::new(self.repository.clone(), pull_request, self.colors);
        if let Some(viewer) = &self.viewer {
            conversation.sign(viewer.clone());
        }
        conversation.highlight(self.diff.theme.syntax.clone());
        conversation.present(self.diff.presentation);
        conversation.support(self.features.clone());
        conversation.label(self.labels());
        self.commit = None;
        self.tab = Tab::Conversation;
        self.page = Some(Viewing {
            commits: Commits::new(conversation.heading()),
            checks: Checks::new(conversation.heading(), self.features.clone()),
            conversation,
            palette: Picker::new(self.tints.picker()),
            pending: Pending::default(),
            notice: None,
        });
    }

    fn detailed(&mut self, id: &str, detailed: glean::forge::Result<Details>) -> Result<()> {
        let Some(page) = &mut self.page else {
            return Ok(());
        };
        if page.conversation.pull_request().id != id {
            return Ok(());
        }
        match detailed {
            Ok(details) => {
                let commits: Vec<Commit> = details
                    .timeline
                    .iter()
                    .filter_map(|activity| match activity {
                        Activity::Commit(commit) => Some(commit.clone()),
                        _ => None,
                    })
                    .collect();
                let checks = details.checks.clone();
                page.conversation.load(details);
                page.commits.list(page.conversation.heading(), commits);
                page.checks.list(page.conversation.heading(), checks);
            }
            Err(error) => {
                page.notice = page.conversation.fail(error.to_string());
                return Ok(());
            }
        }
        if let Some(reviewing) = self.reviewing.as_mut().filter(|read| read.pull_request().id == id)
        {
            reviewing.head(page.conversation.heading());
            reviewing.discuss(&page.conversation.reading(), page.conversation.threads())?;
        }

        Ok(())
    }

    fn paged(&mut self, key: KeyEvent, session: &mut Session, loader: &Loader) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        page.notice = None;
        let (action, count) = if page.palette.is_open() {
            match page.palette.key(Key::from(key)) {
                Outcome::Typed => {
                    let query = page.palette.query().to_owned();
                    page.palette.search(&query);
                    (None, None)
                }
                Outcome::Chosen { target, .. } => (Some(target), None),
                Outcome::Closed | Outcome::Nothing => (None, None),
            }
        } else {
            let holding = match self.tab {
                Tab::Commits => vec![page::COMMITS],
                Tab::Checks => vec![page::CHECKS],
                _ => page.conversation.holding(),
            };
            match self.paging.press(&mut page.pending, Key::from(key), &holding) {
                Pressed::Command { command, count } => (Some(command), count),
                Pressed::Pending | Pressed::Nothing => (None, None),
            }
        };
        match action {
            Some(page::Action::NextTab) => self.show(self.tab.turned(true), loader),
            Some(page::Action::PreviousTab) => self.show(self.tab.turned(false), loader),
            Some(page::Action::Commits) => self.show(Tab::Commits, loader),
            Some(page::Action::Checks) => self.show(Tab::Checks, loader),
            Some(action)
                if self.tab == Tab::Commits && self.listed(action, count, session, loader) => {}
            Some(action)
                if self.tab == Tab::Checks && self.checked(action, count, session, loader) => {}
            action => return self.acted(action, count, loader),
        }

        false
    }

    fn listed(
        &mut self,
        action: page::Action,
        count: Option<usize>,
        session: &mut Session,
        loader: &Loader,
    ) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        match action {
            page::Action::Next | page::Action::Previous => {
                for _ in 0..count.unwrap_or(1) {
                    page.commits.run(action);
                }
            }
            page::Action::HalfPageDown
            | page::Action::HalfPageUp
            | page::Action::PageDown
            | page::Action::PageUp
            | page::Action::Top
            | page::Action::Bottom => page.commits.run(action),
            page::Action::Open | page::Action::Fold => {
                if let Some((index, _)) = page.commits.selected() {
                    self.step(index, loader);
                }
            }
            page::Action::Copy => {
                if let Some((_, commit)) = page.commits.selected() {
                    page.notice = Some(match session.copy(&commit.id) {
                        Ok(()) => format!("copied {}", commit.id),
                        Err(error) => error.to_string(),
                    });
                }
            }
            _ => return false,
        }

        true
    }

    fn checked(
        &mut self,
        action: page::Action,
        count: Option<usize>,
        session: &mut Session,
        loader: &Loader,
    ) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        let mut wanted = None;
        let mut again = None;
        match action {
            page::Action::Next | page::Action::Previous => {
                for _ in 0..count.unwrap_or(1) {
                    page.checks.run(action);
                }
            }
            page::Action::HalfPageDown
            | page::Action::HalfPageUp
            | page::Action::PageDown
            | page::Action::PageUp
            | page::Action::Top
            | page::Action::Bottom => page.checks.run(action),
            page::Action::Open | page::Action::Fold => wanted = page.checks.open(),
            page::Action::Collapse => page.checks.fold(),
            page::Action::Aside => {
                page.checks.back();
            }
            page::Action::Across => wanted = page.checks.across(),
            page::Action::Rerun => again = Some(page.checks.run_under_cursor()),
            page::Action::Copy => {
                if let Some(text) = page.checks.copied() {
                    page.notice = Some(match session.copy(&text) {
                        Ok(()) => "copied".to_owned(),
                        Err(error) => error.to_string(),
                    });
                }
            }
            page::Action::Back => return page.checks.back(),
            page::Action::Browse => {
                let Some(url) = page.checks.selected().and_then(|check| check.url.clone()) else {
                    return false;
                };
                page.notice = Some(match open::that_detached(&url) {
                    Ok(()) => "opened the check in the browser".to_owned(),
                    Err(error) => format!("could not open the browser: {error}"),
                });
            }
            _ => return false,
        }
        self.want(wanted, loader);
        if let Some(run) = again {
            self.offer(run);
        }
        self.collect(loader);

        true
    }

    fn want(&mut self, wanted: Option<Wanted>, loader: &Loader) {
        match wanted {
            Some(Wanted::Log(job)) => {
                if let Some(pull_request) = self.pull_request() {
                    loader.log(&pull_request, job);
                }
            }
            Some(Wanted::Rerun { run, failed }) => {
                let doing = if failed {
                    "Yes, run the failed jobs again"
                } else {
                    "Yes, run every job again"
                };
                self.confirm("re-run", doing, Write::Rerun { run, failed });
            }
            None => {}
        }
    }

    fn offer(&mut self, run: Option<(String, bool)>) {
        let Some((run, failed)) = run else {
            self.tell("there is no workflow here to run again".to_owned());
            return;
        };
        let mut entries = vec![Entry::new(Choice::Nothing, "No, leave it")];
        if failed {
            let write = Write::Rerun { run: run.clone(), failed: true };
            entries.push(Entry::new(Choice::Do(write), "Re-run failed jobs"));
        }
        entries
            .push(Entry::new(Choice::Do(Write::Rerun { run, failed: false }), "Re-run all jobs"));
        self.choosing.open("re-run", entries);
    }

    fn collect(&mut self, loader: &Loader) {
        if let Some(page) = self.page.as_mut().filter(|_| self.tab == Tab::Checks)
            && let Some(run) = page.checks.wanted()
        {
            loader.artifacts(page.conversation.pull_request(), run);
        }
    }

    fn collected(
        &mut self,
        id: &str,
        run: &str,
        listed: std::result::Result<Vec<Artifact>, String>,
    ) {
        if let Some(page) = &mut self.page
            && page.conversation.pull_request().id == id
        {
            page.checks.collected(run, listed);
        }
    }

    fn logged(&mut self, id: &str, job: &str, read: std::result::Result<String, String>) {
        if let Some(page) = &mut self.page
            && page.conversation.pull_request().id == id
        {
            page.checks.log(job, read);
        }
    }

    fn step(&mut self, index: usize, loader: &Loader) {
        let Some(page) = &mut self.page else {
            return;
        };
        let Some(commit) = page.commits.get(index).map(|commit| commit.id.clone()) else {
            self.tell("there is no commit that way".to_owned());
            return;
        };
        match &self.checkout {
            Ok(checkout) => {
                let pull_request = page.conversation.pull_request().clone();
                loader.inspect(pull_request, checkout.clone(), index, commit);
            }
            Err(reason) => {
                let reason = reason.clone();
                page.notice = Some(reason.clone());
                self.tell(reason);
            }
        }
    }

    fn inspected(
        &mut self,
        id: &str,
        index: usize,
        inspected: std::result::Result<Changes, String>,
    ) -> Result<()> {
        let Some(page) =
            self.page.as_mut().filter(|page| page.conversation.pull_request().id == id)
        else {
            return Ok(());
        };
        let changes = match inspected {
            Ok(changes) => changes,
            Err(reason) => {
                page.notice = Some(reason.clone());
                self.tell(reason);
                return Ok(());
            }
        };
        let Some(commit) = page.commits.get(index) else {
            return Ok(());
        };
        let short: String = commit.id.chars().take(7).collect();
        let named =
            format!("commit {}/{} {short} {}", index + 1, page.commits.len(), commit.headline);
        let comparison = changes.comparison.clone();
        let mut reviewing = Reviewing::new(
            page.conversation.heading(),
            changes,
            self.diff.presentation,
            self.diff.theme.clone(),
            self.diff.keymap.clone().retain(|binding| !diff::WRITING.contains(&binding.name)),
        )?;
        reviewing.inspect(named);
        page.commits.go(index);
        page.notice = None;
        self.commit = Some(Inspecting { index, reviewing, comparison });
        self.tab = Tab::Commits;

        Ok(())
    }

    fn inspect(&mut self, key: KeyEvent, session: &mut Session, loader: &Loader) -> Result<bool> {
        let Some(open) = &mut self.commit else {
            return Ok(false);
        };
        let index = open.index;
        match open.reviewing.key(Key::from(key))? {
            Asked::Nothing | Asked::Mark { .. } => {}
            Asked::Show(tab) => self.show(tab, loader),
            Asked::Turn(forward) => self.show(Tab::Commits.turned(forward), loader),
            Asked::Step(true) => self.step(index + 1, loader),
            Asked::Step(false) => self.step(index.wrapping_sub(1), loader),
            Asked::Back => self.commit = None,
            Asked::Quit => return Ok(true),
            Asked::Settings => self.configure(Pane::Settings),
            Asked::Keys => self.configure(Pane::Keys),
            Asked::Browse => {
                let opened = open::that_detached(&open.reviewing.pull_request().url);
                open.reviewing.notify(match opened {
                    Ok(()) => "opened in the browser".to_owned(),
                    Err(error) => format!("could not open the browser: {error}"),
                });
            }
            Asked::Copy(text) => open.reviewing.notify(match session.copy(&text) {
                Ok(()) => format!("copied {text}"),
                Err(error) => error.to_string(),
            }),
            Asked::Peek { path, line } => {
                let read = match &self.checkout {
                    Ok(checkout) => {
                        checkout.file(&open.comparison, &path).map_err(|error| error.to_string())
                    }
                    Err(reason) => Err(reason.clone()),
                };
                match read {
                    Ok(content) => open.reviewing.peek(path, &content, line)?,
                    Err(reason) => open.reviewing.notify(reason),
                }
            }
            Asked::Reply { .. }
            | Asked::Resolve { .. }
            | Asked::Comment { .. }
            | Asked::Submit
            | Asked::Approve
            | Asked::Delete(_)
            | Asked::Edit(_) => {
                open.reviewing.notify("a commit's diff is for reading: comment from Files changed");
            }
        }

        Ok(false)
    }

    fn acted(
        &mut self,
        action: Option<page::Action>,
        count: Option<usize>,
        loader: &Loader,
    ) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        match action {
            None => {}
            Some(page::Action::Quit) => return true,
            Some(page::Action::Back) => self.leave(),
            Some(page::Action::Palette) => {
                let holding = match self.tab {
                    Tab::Commits => vec![page::COMMITS],
                    Tab::Checks => vec![page::CHECKS],
                    _ => page.conversation.holding(),
                };
                page.palette.open("command", page::commands(&self.paging, &holding));
            }
            Some(page::Action::Browse) => {
                let opened = open::that_detached(&page.conversation.pull_request().url);
                page.notice = Some(match opened {
                    Ok(()) => "opened in the browser".to_owned(),
                    Err(error) => format!("could not open the browser: {error}"),
                });
            }
            Some(page::Action::Reload) => {
                loader.detail(page.conversation.pull_request());
                if self.reviewing.is_some() {
                    loader.viewed(page.conversation.pull_request());
                }
                page.notice = Some("reloading…".to_owned());
            }
            Some(page::Action::Files) => self.files(loader),
            Some(page::Action::Comment) => self.write_on(Subject::PullRequest),
            Some(page::Action::Reply) => {
                if let Some(subject) = page.conversation.replying() {
                    self.write_on(subject);
                }
            }
            Some(page::Action::Submit) => self.submit(),
            Some(action @ (page::Action::Delete | page::Action::Edit)) => {
                match page.conversation.own() {
                    Some(own) if action == page::Action::Edit => self.amend(own),
                    Some(own) => self.remove(own),
                    None => page.notice = Some("nothing of yours is under the cursor".to_owned()),
                }
            }
            Some(page::Action::Resolve) => {
                let thread = page.conversation.thread();
                if let Some((thread, resolved)) =
                    thread.map(|thread| (thread.id.clone(), !thread.resolved))
                {
                    self.resolve(thread, resolved, loader);
                }
            }
            Some(page::Action::Approve) => self.write_on(Subject::Review(Verdict::Approve)),
            Some(page::Action::Merge) => self.land(),
            Some(page::Action::Draft) => {
                self.confirm("draft", "Yes, convert it to a draft", Write::Draft(true));
            }
            Some(page::Action::Close) => {
                self.confirm("close", "Yes, close it", Write::Close(true));
            }
            Some(moving @ (page::Action::Next | page::Action::Previous)) => {
                for _ in 0..count.unwrap_or(1) {
                    page.conversation.run(moving);
                }
            }
            Some(page::Action::Settings) => self.configure(Pane::Settings),
            Some(page::Action::Keys) => self.configure(Pane::Keys),
            Some(other) => page.conversation.run(other),
        }

        false
    }

    fn files(&mut self, loader: &Loader) {
        let Some(page) = &mut self.page else {
            return;
        };
        let pull_request = page.conversation.pull_request().clone();
        let read =
            self.reviewing.as_ref().is_some_and(|read| read.pull_request().id == pull_request.id);
        if read {
            self.tab = Tab::Files;
            return;
        }
        match &self.checkout {
            Ok(checkout) => {
                page.notice = Some(format!("fetching #{}…", pull_request.number));
                self.opening = Some(pull_request.id.clone());
                loader.viewed(&pull_request);
                loader.open(pull_request, checkout.clone());
            }
            Err(reason) => page.notice = Some(reason.clone()),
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
                if let Some(page) = &mut self.page {
                    page.notice = None;
                }
                self.comparison = Some(changes.comparison.clone());
                let heading = match &self.page {
                    Some(page) if page.conversation.pull_request().id == pull_request.id => {
                        page.conversation.heading()
                    }
                    _ => Heading {
                        repository: self.repository.clone(),
                        pull_request,
                        viewer: self.viewer.clone(),
                        commits: None,
                        checks: None,
                        colors: self.colors,
                    },
                };
                let mut reviewing = Reviewing::new(
                    heading,
                    changes,
                    self.diff.presentation,
                    self.diff.theme.clone(),
                    self.diff.keymap.clone(),
                )?;
                if let Some(page) = &self.page {
                    reviewing.discuss(&page.conversation.reading(), page.conversation.threads())?;
                }
                self.tab = Tab::Files;
                self.reviewing = Some(reviewing);
                if let Some((id, viewed)) = self.viewed.take() {
                    self.viewed(id, viewed);
                }
            }
            Err(reason) => match &mut self.page {
                Some(page) => page.notice = Some(reason),
                None => self.notice = Some(reason),
            },
        }

        Ok(())
    }

    fn viewed(&mut self, id: String, viewed: std::result::Result<Vec<PathBuf>, String>) {
        let Some(reviewing) = self.reviewing.as_mut().filter(|read| read.pull_request().id == id)
        else {
            self.viewed = Some((id, viewed));
            return;
        };
        match viewed {
            Ok(paths) => reviewing.viewed(paths),
            Err(reason) => reviewing.notify(format!("could not read viewed marks: {reason}")),
        }
    }

    fn review(&mut self, key: KeyEvent, session: &mut Session, loader: &Loader) -> Result<bool> {
        let Some(reviewing) = &mut self.reviewing else {
            return Ok(false);
        };
        match reviewing.key(Key::from(key))? {
            Asked::Nothing | Asked::Step(_) => {}
            Asked::Show(tab) => self.show(tab, loader),
            Asked::Turn(forward) => self.show(Tab::Files.turned(forward), loader),
            Asked::Back => self.leave(),
            Asked::Quit => return Ok(true),
            Asked::Settings => self.configure(Pane::Settings),
            Asked::Keys => self.configure(Pane::Keys),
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
            Asked::Mark { path, viewed } => {
                loader.mark(reviewing.pull_request().clone(), path, viewed);
            }
            Asked::Reply { thread, author } => {
                self.write_on(Subject::Thread { id: thread, author });
            }
            Asked::Resolve { thread, resolved } => self.resolve(thread, resolved, loader),
            Asked::Comment { path, side, lines } => {
                self.write_on(Subject::Lines { path, side, lines });
            }
            Asked::Submit => self.submit(),
            Asked::Approve => self.write_on(Subject::Review(Verdict::Approve)),
            Asked::Delete(own) => self.remove(own),
            Asked::Edit(own) => self.amend(own),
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
            MouseEventKind::Down(MouseButton::Left) => self.listing.click(mouse.column, mouse.row),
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
        if let Some(open) = &mut self.settings {
            frame.render_widget(&mut open.page, frame.area());
            return;
        }
        self.shown(frame);
        if let Some(composer) = &mut self.composer {
            let [above, _] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
            frame.render_widget(composer, above);
        }
        frame.render_widget(&self.choosing, frame.area());
    }

    fn shown(&mut self, frame: &mut Frame) {
        if let Some(open) = self.commit.as_mut().filter(|_| self.tab == Tab::Commits) {
            frame.render_widget(&mut open.reviewing, frame.area());
            return;
        }
        if let Some(reviewing) = self.reviewing.as_mut().filter(|_| self.tab == Tab::Files) {
            frame.render_widget(reviewing, frame.area());
            return;
        }
        if let Some(page) = &mut self.page {
            let listing = self.tab == Tab::Commits;
            page.conversation.at(Timestamp::now());
            page.commits.at(Timestamp::now());
            page.checks.at(Timestamp::now());
            let [above, bottom] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
            let (status, holding, hinted) = if listing {
                (page.commits.status(), vec![page::COMMITS], &page::LISTED[..])
            } else if self.tab == Tab::Checks {
                (page.checks.status(), vec![page::CHECKS], &page::CHECKED[..])
            } else {
                (page.conversation.status(), page.conversation.holding(), &page::HINTED[..])
            };
            let footer = Footer {
                status: Line::raw(status),
                notice: page.notice.clone(),
                styles: self.tints.footer(),
                ..Footer::picking(&self.paging, &page.pending, &holding, hinted)
            };
            if listing {
                frame.render_widget(&mut page.commits, above);
            } else if self.tab == Tab::Checks {
                frame.render_widget(&mut page.checks, above);
            } else {
                frame.render_widget(&mut page.conversation, above);
            }
            frame.render_widget(&page.palette.hinting(footer), bottom);
            frame.render_widget(&page.palette, frame.area());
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

fn searched<T>(picker: &mut Picker<T>, text: &str) {
    if matches!(picker.paste(text), Outcome::Typed) {
        let query = picker.query().to_owned();
        picker.search(&query);
    }
}

fn config(flags: &Config) -> Result<Config> {
    let file = config::Settings::of::<Config>("glean")?;
    let flags = config::Settings::serialized(flags)?;

    Ok(file.over(flags).parse()?)
}

fn values(flags: &Config) -> Result<Values> {
    let file = config::Settings::of::<Config>("glean")?;
    let flagged = config::Settings::serialized(flags)?;
    let written = file.table().clone();
    let effective: Config = file.over(flagged.clone()).parse()?;
    let effective = config::Settings::serialized(&effective.resolved())?;
    let defaults = config::Settings::serialized(&Config::default().resolved())?;

    Ok(Values {
        effective: effective.table().clone(),
        written,
        flagged: flagged.table().clone(),
        defaults: defaults.table().clone(),
    })
}

fn written(path: &[String], value: Option<&toml::Value>) -> Result<()> {
    let mut document = config::Document::open("glean")?;
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    match value {
        Some(value) => document.set(&path, value),
        None => document.remove(&path),
    }

    Ok(document.save()?)
}

fn rebound(before: &Rebindings, after: &Rebindings) -> Result<()> {
    let mut document = config::Document::open("glean")?;
    for name in before.commands.keys().filter(|name| !after.commands.contains_key(*name)) {
        document.remove(&["keys", name]);
    }
    for (name, keys) in &after.commands {
        let keys = keys.iter().map(|sequence| toml::Value::String(sequence.to_string())).collect();
        document.set(&["keys", name], &toml::Value::Array(keys));
    }

    Ok(document.save()?)
}
