//! That a pull request's page draws its timeline in boxes on a rail, and that the cursor walks it.

use std::path::PathBuf;

use glean::model::{
    Activity, Branch, Change, ChangeKind, Check, CheckState, Comment, Commit, Details, Label,
    Mergeability, Placement, PullRequest, Repository, Review, ReviewDecision, ReviewState,
    Reviewer, Role, Standing, State, Thread,
};
use glean::page;
use glean::page::Action;
use glean::ui::{Colors, Conversation, Subject, Tab};
use hue::Rgb;
use jiff::{SignedDuration, Timestamp};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use sift::diff::Side;

fn now() -> Timestamp {
    "2026-11-27T12:00:00Z".parse().expect("the test spells its moment right")
}

fn hours(ago: i64) -> Timestamp {
    now() - SignedDuration::from_hours(ago)
}

fn pull_request() -> PullRequest {
    PullRequest {
        id: "PR_42".to_owned(),
        number: 42,
        url: "https://github.com/MSILycanthropy/sift/pull/42".to_owned(),
        title: "Highlight with lumis, its themes, and no SQL".to_owned(),
        author: "alice".to_owned(),
        state: State::Open,
        base: Branch { name: "main".to_owned(), commit: String::new() },
        head: Branch { name: "lumis-highlighter".to_owned(), commit: String::new() },
        created: hours(72),
        updated: hours(1),
        labels: vec![
            Label { name: "syntax".to_owned(), color: Rgb::new(0x1d, 0x76, 0xdb) },
            Label { name: "breaking".to_owned(), color: Rgb::new(0xd7, 0x3a, 0x4a) },
        ],
        comments: 7,
        standing: Some(Standing {
            review_decision: Some(ReviewDecision::ChangesRequested),
            checks: Some(CheckState::Running),
            mergeability: Mergeability::Clean,
            requested_reviewers: vec!["carol".to_owned()],
            added: 318,
            removed: 204,
            changed_files: 12,
        }),
    }
}

fn comment(id: &str, author: &str, body: &str, ago: i64) -> Comment {
    Comment {
        id: id.to_owned(),
        author: author.to_owned(),
        role: Role::None,
        body: body.to_owned(),
        created: hours(ago),
        edited: false,
        pending: false,
    }
}

fn commit(id: &str, headline: &str, checks: CheckState, ago: i64) -> Activity {
    Activity::Commit(Commit {
        id: id.to_owned(),
        headline: headline.to_owned(),
        author: "alice".to_owned(),
        created: hours(ago),
        checks: Some(checks),
    })
}

fn details() -> Details {
    let asked = ChangeKind::ReviewRequested { reviewer: "bob".to_owned() };
    Details {
        role: Role::Owner,
        body: "Moves highlighting off inkjet and onto lumis. Themes come from lumis too, so \
               `syntax-theme` names one of its built-ins.\n\nSQL goes: its grammar alone was a \
               third of the binary."
            .to_owned(),
        timeline: vec![
            commit("a7d8430aaaaaaaaa", "feat(sift)!: highlight with lumis", CheckState::Passed, 70),
            Activity::Change(Change { actor: "alice".to_owned(), at: hours(69), kind: asked }),
            Activity::Review(Review {
                id: "PRR_1".to_owned(),
                author: "bob".to_owned(),
                state: ReviewState::ChangesRequested,
                body: "Mostly there. One question on the fallback.".to_owned(),
                submitted: Some(hours(48)),
            }),
            commit(
                "3f09c1ebbbbbbbbb",
                "fix(config): refuse an unknown theme",
                CheckState::Running,
                5,
            ),
            Activity::Comment(comment("IC_1", "carol", "Looks good from here.", 3)),
            Activity::Review(Review {
                id: "PRR_2".to_owned(),
                author: "dave".to_owned(),
                state: ReviewState::Approved,
                body: String::new(),
                submitted: Some(hours(1)),
            }),
        ],
        threads: vec![
            Thread {
                id: "T_1".to_owned(),
                review: Some("PRR_1".to_owned()),
                path: PathBuf::from("src/syntax.rs"),
                placement: Placement::Lines { side: Side::New, lines: 41..=41 },
                excerpt:
                    "@@ -38,3 +38,4 @@\n+    let theme = themes::get(name).unwrap_or(DEFAULT);"
                        .to_owned(),
                comments: vec![
                    comment("C_1", "bob", "Should an unknown name be an error instead?", 48),
                    comment("C_2", "alice", "It is now: config refuses it.", 5),
                ],
                resolved: false,
            },
            Thread {
                id: "T_2".to_owned(),
                review: Some("PRR_1".to_owned()),
                path: PathBuf::from("src/theme.rs"),
                placement: Placement::Outdated { side: Side::New, lines: 12..=12 },
                excerpt: "@@ -12 +12 @@\n-old".to_owned(),
                comments: vec![comment("C_3", "bob", "Typo.", 48)],
                resolved: true,
            },
        ],
        reviewers: vec![
            Reviewer { login: "bob".to_owned(), state: Some(ReviewState::ChangesRequested) },
            Reviewer { login: "dave".to_owned(), state: Some(ReviewState::Approved) },
            Reviewer { login: "carol".to_owned(), state: None },
        ],
        assignees: vec!["alice".to_owned()],
        participants: vec!["alice".to_owned(), "bob".to_owned(), "carol".to_owned()],
        checks: vec![
            Check { name: "fmt".to_owned(), state: CheckState::Passed, url: None },
            Check { name: "clippy".to_owned(), state: CheckState::Passed, url: None },
            Check { name: "test".to_owned(), state: CheckState::Running, url: None },
        ],
        merge_methods: Vec::new(),
    }
}

fn page() -> Conversation {
    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let mut page = Conversation::new(repository, pull_request(), Colors::default());
    page.at(now());

    page
}

fn loaded() -> Conversation {
    let mut page = page();
    page.load(details());

    page
}

fn screen(page: &mut Conversation, width: u16, height: u16) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_page_is_a_header_a_timeline_of_boxes_and_a_sidebar() {
    insta::assert_snapshot!(screen(&mut loaded(), 120, 52));
}

#[test]
fn a_terminal_too_narrow_for_the_sidebar_gives_its_room_to_the_timeline() {
    insta::assert_snapshot!(screen(&mut loaded(), 80, 30));
}

#[test]
fn a_page_still_on_its_way_shows_what_the_list_knew() {
    insta::assert_snapshot!(screen(&mut page(), 100, 14));
}

#[test]
fn a_page_that_failed_to_load_shows_the_reason() {
    let mut page = page();
    assert_eq!(page.fail("GitHub answered 502"), None);

    insta::assert_snapshot!(screen(&mut page, 100, 10));
}

#[test]
fn the_cursor_walks_the_timeline_an_entry_at_a_time() {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 52);
    assert_eq!(page.status(), "#42 Open · 1/10");

    page.run(Action::Next);
    page.run(Action::Next);
    assert_eq!(page.status(), "#42 Open · 3/10");

    page.run(Action::Bottom);
    assert_eq!(page.status(), "#42 Open · 10/10");

    page.run(Action::Top);
    assert_eq!(page.status(), "#42 Open · 1/10");
}

#[test]
fn a_folded_box_says_how_much_it_is_hiding() {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 52);
    page.run(Action::Fold);
    let folded = screen(&mut page, 120, 13);
    assert!(folded.contains("\u{eb70} 4 lines folded"));
    assert!(!folded.contains("Moves highlighting"));

    page.run(Action::Fold);
    assert!(screen(&mut page, 120, 13).contains("Moves highlighting"));
    page.run(Action::Fold);

    insta::assert_snapshot!(screen(&mut page, 120, 13));
}

#[test]
fn resolved_threads_start_open_and_shut_when_asked() {
    let mut page = loaded();
    assert!(screen(&mut page, 120, 70).contains("Typo."));

    page.run(Action::Resolved);
    assert!(!screen(&mut page, 120, 70).contains("Typo."));
}

#[test]
fn the_view_follows_the_cursor_down_a_page_too_short_for_the_timeline() {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 20);
    page.run(Action::Bottom);

    insta::assert_snapshot!(screen(&mut page, 120, 20));
}

#[test]
fn the_reader_is_you_and_a_merged_pull_request_says_it_merged() {
    let mut page = loaded();
    page.sign("alice");
    assert!(screen(&mut page, 120, 12).contains("you want to merge 2 commits into main"));

    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let merged = PullRequest { state: State::Merged, ..pull_request() };
    let mut page = Conversation::new(repository, merged, Colors::default());
    page.load(details());
    let drawn = screen(&mut page, 120, 80);

    assert!(drawn.contains("alice merged 2 commits into main"));
    assert!(drawn.contains("This pull request is merged"));
}

#[test]
fn a_review_asked_of_someone_github_does_not_name_is_just_a_review_asked_for() {
    let mut details = details();
    details.timeline = vec![Activity::Change(Change {
        actor: "alice".to_owned(),
        at: hours(2),
        kind: ChangeKind::ReviewRequested { reviewer: String::new() },
    })];
    let mut page = page();
    page.load(details);

    assert!(screen(&mut page, 120, 30).contains("alice requested a review  ·"));
}

#[test]
fn a_click_on_a_tab_names_it_and_the_ones_that_do_not_open_name_nothing() {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 30);

    assert_eq!(page.tab_at(6, 5), Some(Tab::Conversation));
    assert_eq!(page.tab_at(30, 5), None);
    assert_eq!(page.tab_at(60, 5), Some(Tab::Files));
    assert_eq!(page.tab_at(60, 4), None);
}

#[test]
fn a_page_too_small_to_draw_in_does_not_panic() {
    for (width, height) in [(0, 0), (1, 1), (10, 4), (30, 8), (200, 3)] {
        let _ = screen(&mut loaded(), width, height);
        let _ = screen(&mut page(), width, height);
    }
}

fn on_the_first_thread() -> Conversation {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 52);
    for _ in 0..4 {
        page.run(Action::Next);
    }

    page
}

#[test]
fn each_thread_of_a_review_is_a_stop_of_its_own_that_can_be_replied_to() {
    let page = on_the_first_thread();

    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
    assert_eq!(page.holding(), [page::THREAD]);
    assert_eq!(
        page.replying(),
        Some(Subject::Thread { id: "T_1".to_owned(), author: "bob".to_owned() })
    );
}

#[test]
fn away_from_a_thread_there_is_nothing_to_reply_to() {
    let page = loaded();

    assert_eq!((page.thread(), page.replying()), (None, None));
    assert_eq!(page.holding(), [] as [&str; 0]);
}

#[test]
fn a_reply_to_a_thread_the_reader_opened_is_a_reply_to_themselves() {
    let mut page = on_the_first_thread();
    page.sign("bob");

    assert_eq!(
        page.replying(),
        Some(Subject::Thread { id: "T_1".to_owned(), author: "yourself".to_owned() })
    );
}

#[test]
fn folding_a_thread_shuts_it_to_one_line_with_its_count() {
    let mut page = on_the_first_thread();
    page.run(Action::Fold);
    let shut = screen(&mut page, 120, 52);

    assert!(shut.contains("\u{eb70} src/syntax.rs"));
    assert!(shut.contains("2 comments"));
    assert!(!shut.contains("Should an unknown name be an error instead?"));
}
