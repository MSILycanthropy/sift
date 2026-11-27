//! That a pull request's diff is drawn in Glean's frame, and that its keys ask the right things of the program.

use std::path::PathBuf;

use glean::checkout::Changes;
use glean::diff;
use glean::model::{Branch, PullRequest, Repository, State};
use glean::ui::{Asked, Colors, Heading, Reviewing};
use jiff::Timestamp;
use keys::{Key, Sequence};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use sift::diff::{FileDiff, Source};
use sift::git::{Comparison, Content, FileChange, Status};
use sift::theme::Theme;
use sift::ui::Presentation;

fn modified(path: &str, old: &str, new: &str) -> FileChange {
    FileChange {
        status: Status::Modified,
        path: PathBuf::from(path),
        previous: None,
        generated: false,
        content: Content::Text(FileDiff::compute(Source::new(old), Source::new(new))),
    }
}

fn pull_request() -> PullRequest {
    PullRequest {
        id: "PR_41".to_owned(),
        number: 41,
        url: "https://github.com/MSILycanthropy/sift/pull/41".to_owned(),
        title: "Change the total".to_owned(),
        author: "alice".to_owned(),
        state: State::Open,
        base: Branch::default(),
        head: Branch::default(),
        created: Timestamp::UNIX_EPOCH,
        updated: Timestamp::UNIX_EPOCH,
        labels: Vec::new(),
        comments: 0,
        standing: None,
    }
}

fn heading() -> Heading {
    Heading {
        repository: Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() },
        pull_request: pull_request(),
        viewer: None,
        commits: 3,
        checks: 4,
        colors: Colors::default(),
    }
}

fn reviewing() -> Reviewing {
    let changes = Changes {
        comparison: Comparison::default(),
        changes: vec![
            modified("src/total.rs", "let total = 1;\n", "let total = 42;\n"),
            modified("src/other.rs", "one\n", "two\n"),
        ],
        files: vec![
            PathBuf::from("README.md"),
            PathBuf::from("src/other.rs"),
            PathBuf::from("src/total.rs"),
        ],
    };
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let mut reviewing =
        Reviewing::new(heading(), changes, Presentation::default(), Theme::default(), keymap)
            .expect("the review draws");
    let _ = screen(&mut reviewing, 100, 18);

    reviewing
}

fn press(reviewing: &mut Reviewing, keys: &str) -> Asked {
    let sequence: Sequence = keys.parse().expect("the test spells its keys right");
    let mut asked = Asked::Nothing;
    for key in sequence.keys() {
        asked = reviewing.key(*key).expect("the key is taken");
    }

    asked
}

fn typed(reviewing: &mut Reviewing, text: &str) {
    for character in text.chars() {
        let key: Key = character.to_string().parse().expect("a character is a key");
        reviewing.key(key).expect("the key is taken");
    }
}

fn screen(reviewing: &mut Reviewing, width: u16, height: u16) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    reviewing.render(area, &mut buffer);
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_diff_is_drawn_under_the_pull_requests_tabs_and_over_a_footer() {
    insta::assert_snapshot!(screen(&mut reviewing(), 100, 18));
}

#[test]
fn q_and_escape_ask_to_go_back_to_the_list() {
    assert_eq!(press(&mut reviewing(), "q"), Asked::Back);
    assert_eq!(press(&mut reviewing(), "Esc"), Asked::Back);
}

#[test]
fn escape_lets_go_of_a_selection_before_it_goes_back() {
    let mut reviewing = reviewing();
    press(&mut reviewing, "V");

    assert_eq!(press(&mut reviewing, "Esc"), Asked::Nothing);
    assert_eq!(press(&mut reviewing, "Esc"), Asked::Back);
}

#[test]
fn tab_and_shift_tab_ask_for_the_conversation() {
    assert_eq!(press(&mut reviewing(), "Tab"), Asked::Conversation);
    assert_eq!(press(&mut reviewing(), "S-Tab"), Asked::Conversation);
}

#[test]
fn a_click_on_the_conversation_tab_asks_for_the_conversation() {
    let mut reviewing = reviewing();
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };

    assert_eq!(reviewing.mouse(click(6, 5)).expect("the click is taken"), Asked::Conversation);
    assert_eq!(reviewing.mouse(click(60, 5)).expect("the click is taken"), Asked::Nothing);
}

#[test]
fn copying_and_the_browser_are_asked_of_the_program() {
    let mut reviewing = reviewing();

    assert_eq!(press(&mut reviewing, "yp"), Asked::Copy("src/other.rs".to_owned()));
    assert_eq!(press(&mut reviewing, "gx"), Asked::Browse);
    assert_eq!(press(&mut reviewing, "ZZ"), Asked::Quit);
}

#[test]
fn the_next_file_key_moves_the_review_and_asks_nothing() {
    let mut reviewing = reviewing();

    assert_eq!(press(&mut reviewing, "]f"), Asked::Nothing);
    assert_eq!(press(&mut reviewing, "yp"), Asked::Copy("src/total.rs".to_owned()));
}

#[test]
fn finding_a_file_that_did_not_change_asks_for_its_content() {
    let mut reviewing = reviewing();
    press(&mut reviewing, "/");
    typed(&mut reviewing, "README");

    assert_eq!(
        press(&mut reviewing, "Enter"),
        Asked::Peek { path: PathBuf::from("README.md"), line: None }
    );
}

#[test]
fn a_notice_takes_the_footers_left_until_the_next_key() {
    let mut reviewing = reviewing();
    reviewing.notify("copied src/total.rs");
    assert!(screen(&mut reviewing, 100, 18).contains("copied src/total.rs"));

    press(&mut reviewing, "j");
    assert!(!screen(&mut reviewing, 100, 18).contains("copied src/total.rs"));
}
