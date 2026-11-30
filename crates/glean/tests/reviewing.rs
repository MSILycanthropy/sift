//! That a pull request's diff is drawn in Glean's frame, and that its keys ask the right things of the program.

use std::path::{Path, PathBuf};

use glean::checkout::Changes;
use glean::diff;
use glean::model::{Branch, Comment, Placement, PullRequest, Repository, Role, State, Thread};
use glean::ui::{Asked, Colors, Heading, Own, Reading, Reviewing, Tab};
use jiff::{SignedDuration, Timestamp};
use keys::{Key, Sequence};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use sift::diff::{FileDiff, Side, Source};
use sift::git::{Comparison, Content, FileChange, Status};
use sift::syntax::Syntax;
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
        commits: Some(3),
        checks: Some(4),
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
fn tab_and_shift_tab_ask_for_the_tab_after_and_the_tab_before() {
    assert_eq!(press(&mut reviewing(), "Tab"), Asked::Turn(true));
    assert_eq!(press(&mut reviewing(), "S-Tab"), Asked::Turn(false));
}

#[test]
fn a_click_on_another_tab_asks_for_it_and_one_on_the_tab_showing_asks_for_nothing() {
    let mut reviewing = reviewing();
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };

    assert_eq!(
        reviewing.mouse(click(6, 5)).expect("the click is taken"),
        Asked::Show(Tab::Conversation)
    );
    assert_eq!(
        reviewing.mouse(click(26, 5)).expect("the click is taken"),
        Asked::Show(Tab::Commits)
    );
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

fn said(id: &str, author: &str, body: &str) -> Comment {
    Comment {
        id: id.to_owned(),
        author: author.to_owned(),
        role: Role::None,
        body: body.to_owned(),
        created: Timestamp::UNIX_EPOCH,
        edited: false,
        pending: false,
    }
}

fn thread(id: &str, placement: Placement, resolved: bool) -> Thread {
    Thread {
        id: id.to_owned(),
        review: None,
        path: PathBuf::from("src/other.rs"),
        placement,
        excerpt: String::new(),
        comments: vec![
            said("C_1", "bob", "Why **two**?"),
            said("C_2", "alice", "It reads better:\n\n- shorter\n- clearer"),
        ],
        resolved,
    }
}

fn reading() -> Reading {
    Reading {
        viewer: Some("alice".to_owned()),
        now: Timestamp::UNIX_EPOCH + SignedDuration::from_hours(3),
        colors: Colors::default(),
        syntax: Syntax::default(),
    }
}

#[test]
fn a_thread_is_drawn_under_the_line_it_was_written_on() {
    let mut reviewing = reviewing();
    let open = thread("T_1", Placement::Lines { side: Side::New, lines: 1..=1 }, false);
    reviewing.discuss(&reading(), &[open]).expect("the thread is placed");

    insta::assert_snapshot!(screen(&mut reviewing, 100, 22));
}

#[test]
fn a_resolved_thread_starts_shut_under_its_heading() {
    let mut reviewing = reviewing();
    let shut = thread("T_1", Placement::Lines { side: Side::New, lines: 1..=1 }, true);
    reviewing.discuss(&reading(), &[shut]).expect("the thread is placed");
    let drawn = screen(&mut reviewing, 100, 22);

    assert!(drawn.contains("bob · 2 comments · resolved"));
    assert!(!drawn.contains("It reads better"));
}

#[test]
fn a_thread_on_a_whole_file_is_drawn_above_its_first_line() {
    let mut reviewing = reviewing();
    reviewing.discuss(&reading(), &[thread("T_1", Placement::File, false)]).expect("it is placed");

    insta::assert_snapshot!(screen(&mut reviewing, 100, 22));
}

#[test]
fn a_thread_on_lines_the_diff_no_longer_has_is_counted_and_left_to_the_conversation() {
    let mut reviewing = reviewing();
    let outdated = thread("T_1", Placement::Outdated { side: Side::New, lines: 1..=1 }, false);
    reviewing.discuss(&reading(), std::slice::from_ref(&outdated)).expect("nothing to place");
    let drawn = screen(&mut reviewing, 100, 22);

    assert_eq!(reading().annotations(&[outdated]), Vec::new());
    assert!(drawn.contains("· 1 outdated thread "), "{drawn}");
    assert!(!drawn.contains("Why two?"));
}

#[test]
fn outdated_threads_are_counted_only_on_the_file_they_were_written_in() {
    let mut reviewing = reviewing();
    let outdated = thread("T_1", Placement::Outdated { side: Side::New, lines: 1..=1 }, false);
    reviewing.discuss(&reading(), &[outdated]).expect("nothing to place");
    press(&mut reviewing, "]f");

    assert!(!screen(&mut reviewing, 100, 22).contains("outdated"));
}

#[test]
fn a_notice_takes_the_footers_left_until_the_next_key() {
    let mut reviewing = reviewing();
    reviewing.notify("copied src/total.rs");
    assert!(screen(&mut reviewing, 100, 18).contains("copied src/total.rs"));

    press(&mut reviewing, "j");
    assert!(!screen(&mut reviewing, 100, 18).contains("copied src/total.rs"));
}

#[test]
fn marking_a_file_viewed_asks_the_program_to_tell_the_forge() {
    let mut reviewing = reviewing();

    assert_eq!(
        press(&mut reviewing, "x"),
        Asked::Mark { path: PathBuf::from("src/other.rs"), viewed: true }
    );
    assert_eq!(press(&mut reviewing, "[u"), Asked::Nothing);
}

#[test]
fn unmarking_a_file_asks_the_program_to_take_the_mark_away() {
    let mut reviewing = reviewing();
    reviewing.viewed(vec![PathBuf::from("src/other.rs")]);

    assert_eq!(
        press(&mut reviewing, "x"),
        Asked::Mark { path: PathBuf::from("src/other.rs"), viewed: false }
    );
}

#[test]
fn files_the_forge_says_are_viewed_arrive_marked() {
    let mut reviewing = reviewing();
    reviewing.viewed(vec![PathBuf::from("src/total.rs")]);

    assert!(screen(&mut reviewing, 100, 22).contains("2 files · 1 viewed"));
}

#[test]
fn what_the_forge_says_is_ignored_while_a_mark_is_on_its_way() {
    let mut reviewing = reviewing();
    press(&mut reviewing, "x");
    reviewing.viewed(Vec::new());
    let waiting = screen(&mut reviewing, 100, 22);
    reviewing.marked(Path::new("src/other.rs"), true, None);
    reviewing.viewed(Vec::new());

    assert!(waiting.contains("2 files · 1 viewed"), "{waiting}");
    assert!(!screen(&mut reviewing, 100, 22).contains("viewed ·"));
}

#[test]
fn a_mark_the_forge_refuses_is_taken_back_and_the_footer_says_why() {
    let mut reviewing = reviewing();
    press(&mut reviewing, "x");
    reviewing.marked(Path::new("src/other.rs"), true, Some("could not mark it".to_owned()));
    let drawn = screen(&mut reviewing, 100, 22);

    assert!(drawn.contains("could not mark it"), "{drawn}");
    press(&mut reviewing, "j");
    assert!(!screen(&mut reviewing, 100, 22).contains("1 viewed"));
}

#[test]
fn an_unmark_the_forge_refuses_puts_the_mark_back() {
    let mut reviewing = reviewing();
    reviewing.viewed(vec![PathBuf::from("src/other.rs")]);
    press(&mut reviewing, "x");
    reviewing.marked(Path::new("src/other.rs"), false, Some("could not unmark it".to_owned()));
    press(&mut reviewing, "j");

    assert!(screen(&mut reviewing, 100, 22).contains("2 files · 1 viewed"));
}

fn on_a_thread(resolved: bool) -> Reviewing {
    let mut reviewing = reviewing();
    let open = thread("T_1", Placement::Lines { side: Side::New, lines: 1..=1 }, resolved);
    reviewing.discuss(&reading(), &[open]).expect("the thread is placed");
    press(&mut reviewing, "]d");

    reviewing
}

#[test]
fn replying_on_a_thread_asks_to_write_to_it_and_names_who_opened_it() {
    assert_eq!(
        press(&mut on_a_thread(false), "r"),
        Asked::Reply { thread: "T_1".to_owned(), author: "bob".to_owned() }
    );
}

#[test]
fn resolving_asks_for_the_opposite_of_where_the_thread_stands() {
    assert_eq!(
        press(&mut on_a_thread(false), "R"),
        Asked::Resolve { thread: "T_1".to_owned(), resolved: true }
    );
    assert_eq!(
        press(&mut on_a_thread(true), "R"),
        Asked::Resolve { thread: "T_1".to_owned(), resolved: false }
    );
}

#[test]
fn the_thread_keys_do_nothing_and_are_not_hinted_away_from_a_thread() {
    let mut reviewing = on_a_thread(false);
    let on = screen(&mut reviewing, 100, 22);
    press(&mut reviewing, "gg");
    let away = screen(&mut reviewing, 100, 22);

    assert!(on.contains("r reply  R resolve"));
    assert!(!away.contains("r reply"));
    assert_eq!(press(&mut reviewing, "r"), Asked::Nothing);
    assert_eq!(press(&mut reviewing, "R"), Asked::Nothing);
}

#[test]
fn a_reply_to_a_thread_the_reader_opened_is_a_reply_to_themselves() {
    let changes = Changes {
        comparison: Comparison::default(),
        changes: vec![modified("src/other.rs", "one\n", "two\n")],
        files: vec![PathBuf::from("src/other.rs")],
    };
    let heading = Heading { viewer: Some("bob".to_owned()), ..heading() };
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let mut reviewing =
        Reviewing::new(heading, changes, Presentation::default(), Theme::default(), keymap)
            .expect("the review draws");
    let open = thread("T_1", Placement::Lines { side: Side::New, lines: 1..=1 }, false);
    reviewing.discuss(&reading(), &[open]).expect("the thread is placed");
    let _ = screen(&mut reviewing, 100, 18);
    press(&mut reviewing, "]d");

    assert_eq!(
        press(&mut reviewing, "r"),
        Asked::Reply { thread: "T_1".to_owned(), author: "yourself".to_owned() }
    );
}

fn pending(author: &str) -> Thread {
    let mut waiting = thread("T_1", Placement::Lines { side: Side::New, lines: 1..=1 }, false);
    waiting.comments.push(Comment { pending: true, ..said("C_3", author, "Not sent yet.") });

    waiting
}

fn signed(viewer: &str, threads: &[Thread]) -> Reviewing {
    let changes = Changes {
        comparison: Comparison::default(),
        changes: vec![modified("src/other.rs", "one\ntwo\nthree\n", "one\n2\n3\n")],
        files: vec![PathBuf::from("src/other.rs")],
    };
    let heading = Heading { viewer: Some(viewer.to_owned()), ..heading() };
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let mut reviewing =
        Reviewing::new(heading, changes, Presentation::default(), Theme::default(), keymap)
            .expect("the review draws");
    reviewing.discuss(&reading(), threads).expect("the threads are placed");
    let _ = screen(&mut reviewing, 140, 24);

    reviewing
}

#[test]
fn c_asks_to_comment_on_the_line_under_the_cursor() {
    let mut reviewing = signed("alice", &[]);

    assert_eq!(
        press(&mut reviewing, "c"),
        Asked::Comment { path: PathBuf::from("src/other.rs"), side: Side::New, lines: 1..=1 }
    );
}

#[test]
fn c_with_lines_selected_asks_to_comment_on_all_of_them() {
    let mut reviewing = signed("alice", &[]);
    press(&mut reviewing, "V");
    press(&mut reviewing, "j");

    assert_eq!(
        press(&mut reviewing, "c"),
        Asked::Comment { path: PathBuf::from("src/other.rs"), side: Side::New, lines: 1..=2 }
    );
}

#[test]
fn shift_s_asks_for_a_verdict_and_a_click_on_the_button_asks_to_approve() {
    let mut reviewing = signed("alice", &[]);
    let drawn = screen(&mut reviewing, 140, 24);
    let row = drawn.lines().position(|row| row.contains("Approve")).expect("a button");
    let column = drawn.lines().nth(row).and_then(|row| row.find("Approve")).expect("a button");
    let column = drawn.lines().nth(row).map_or(0, |row| row[..column].chars().count());
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: u16::try_from(column).expect("a column on screen"),
        row: u16::try_from(row).expect("a row on screen"),
        modifiers: KeyModifiers::NONE,
    };

    assert_eq!(press(&mut reviewing, "S"), Asked::Submit);
    assert_eq!(press(&mut reviewing, "A"), Asked::Approve);
    assert_eq!(reviewing.mouse(click).expect("the click is taken"), Asked::Approve);
}

#[test]
fn pending_comments_are_counted_in_the_footer() {
    let mut reviewing = signed("alice", &[pending("alice")]);
    let drawn = screen(&mut reviewing, 140, 24);

    assert!(drawn.contains("review pending (1)"));
}

#[test]
fn a_terminal_too_narrow_for_the_button_goes_without_it() {
    let mut reviewing = signed("alice", &[]);

    assert!(!screen(&mut reviewing, 80, 24).contains("Approve"));
}

#[test]
fn on_a_thread_shift_d_asks_to_delete_and_e_to_edit_the_last_thing_the_reader_said_in_it() {
    let mut mine = signed("alice", &[pending("alice")]);
    press(&mut mine, "]d");
    let mut theirs = signed("carol", &[pending("bob")]);
    press(&mut theirs, "]d");
    let own = Own { id: "C_3".to_owned(), threaded: true, body: "Not sent yet.".to_owned() };

    assert_eq!(press(&mut mine, "D"), Asked::Delete(own.clone()));
    assert_eq!(press(&mut mine, "e"), Asked::Edit(own));
    assert_eq!(press(&mut theirs, "D"), Asked::Nothing);
    assert_eq!(press(&mut theirs, "e"), Asked::Nothing);
    assert!(screen(&mut theirs, 140, 24).contains("you have said nothing in this thread"));
}

#[test]
fn the_approve_button_is_lit_while_the_mouse_is_over_it() {
    let mut reviewing = signed("alice", &[]);
    let area = Rect::new(0, 0, 140, 24);
    let grounds = |reviewing: &mut Reviewing| {
        let mut buffer = Buffer::empty(area);
        reviewing.render(area, &mut buffer);
        let row: Vec<&str> = (0..140).map(|x| buffer[(x, 5)].symbol()).collect();
        let text = row.concat();
        let before = text.find("Approve").map(|at| text[..at].chars().count());
        let x = u16::try_from(before.expect("a button")).expect("a column on screen");
        (x, buffer[(x, 5)].bg)
    };
    let (x, plain) = grounds(&mut reviewing);
    let moved = MouseEvent {
        kind: MouseEventKind::Moved,
        column: x,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    reviewing.mouse(moved).expect("the move is taken");

    assert_ne!(grounds(&mut reviewing).1, plain);
}

#[test]
fn control_comma_asks_for_the_settings() {
    assert_eq!(press(&mut reviewing(), "C-,"), Asked::Settings);
}

#[test]
fn a_commits_diff_names_the_commit_steps_to_its_neighbours_and_offers_no_approval() {
    let mut reviewing = reviewing();
    assert_eq!(press(&mut reviewing, "]g"), Asked::Nothing);
    assert!(screen(&mut reviewing, 100, 18).contains("Approve"));

    reviewing.inspect("commit 2/3 abc1234 Change the total");
    assert_eq!(press(&mut reviewing, "]g"), Asked::Step(true));
    assert_eq!(press(&mut reviewing, "[g"), Asked::Step(false));
    let drawn = screen(&mut reviewing, 100, 18);
    assert!(drawn.contains("commit 2/3 abc1234 Change the total · 2 files"), "{drawn}");
    assert!(!drawn.contains("Approve"), "{drawn}");
}
