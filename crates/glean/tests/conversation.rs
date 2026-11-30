//! That a pull request's page draws its timeline in boxes on a rail, and that the cursor walks it.

use std::path::PathBuf;

use glean::forge::{Feature, Features};
use glean::model::{
    Activity, Branch, Change, ChangeKind, Check, CheckState, Comment, Commit, Details, Label,
    MergeMethod, Mergeability, Placement, PullRequest, Readiness, Repository, Review,
    ReviewDecision, ReviewState, Reviewer, Role, Standing, State, Thread,
};
use glean::page;
use glean::page::Action;
use glean::ui::{Colors, Conversation, Keys, Landing, Own, Subject, Tab};
use hue::Rgb;
use jiff::{SignedDuration, Timestamp};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use sift::diff::Side;
use sift::ui::{Indicators, Presentation};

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
        pending: None,
        state: None,
        auto_merge: None,
        auto_merge_allowed: false,
        readiness: Readiness::Unknown,
        can_bypass: false,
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
            Check {
                name: "fmt".to_owned(),
                state: CheckState::Passed,
                url: None,
                ..Check::default()
            },
            Check {
                name: "clippy".to_owned(),
                state: CheckState::Passed,
                url: None,
                ..Check::default()
            },
            Check {
                name: "test".to_owned(),
                state: CheckState::Running,
                url: None,
                ..Check::default()
            },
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
fn a_click_on_a_tab_names_it_and_a_click_off_the_tabs_names_nothing() {
    let mut page = loaded();
    let _ = screen(&mut page, 120, 30);

    assert_eq!(page.tab_at(6, 5), Some(Tab::Conversation));
    assert_eq!(page.tab_at(30, 5), Some(Tab::Commits));
    assert_eq!(page.tab_at(44, 5), Some(Tab::Checks));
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

#[test]
fn a_pending_review_is_counted_and_the_comment_under_the_cursor_in_a_thread_is_the_viewers_to_change()
 {
    let mut details = details();
    details.pending = Some("PRR_9".to_owned());
    details.threads[0]
        .comments
        .push(Comment { pending: true, ..comment("C_9", "alice", "Hm.", 0) });
    let mut page = page();
    page.load(details);
    page.sign("alice");
    let _ = screen(&mut page, 120, 52);
    while page.thread().is_none() {
        page.run(Action::Next);
    }
    assert_eq!(page.own(), None);
    page.run(Action::Next);
    page.run(Action::Next);

    assert_eq!((page.pending(), page.pending_comments()), (Some("PRR_9"), 1));
    let own = Own { id: "C_9".to_owned(), threaded: true, body: "Hm.".to_owned() };
    assert_eq!(page.own(), Some(own));
    assert!(page.thread().is_some());
    assert!(page.status().ends_with("review pending (1)"));

    page.sign("nobody");
    assert_eq!(page.own(), None);
}

#[test]
fn the_cursor_walks_a_threads_comments_one_at_a_time_and_comes_back_in_at_the_last() {
    let mut page = loaded();
    page.sign("alice");
    let _ = screen(&mut page, 120, 52);
    while page.thread().is_none() {
        page.run(Action::Next);
    }
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
    assert_eq!(page.own(), None);

    page.run(Action::Next);
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
    assert_eq!(page.own().map(|own| own.id), Some("C_2".to_owned()));

    page.run(Action::Next);
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_2"));
    page.run(Action::Previous);
    assert_eq!(page.own().map(|own| own.id), Some("C_2".to_owned()));
    page.run(Action::Previous);
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
    assert_eq!(page.own(), None);
}

#[test]
fn the_comment_under_the_cursor_in_a_thread_is_washed_and_the_others_are_not() {
    let mut page = loaded();
    let area = Rect::new(0, 0, 120, 52);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    while page.thread().is_none() {
        page.run(Action::Next);
    }
    page.run(Action::Next);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    let tints = Colors::default().tints;
    let wash = ratatui::style::Color::from(tints.under_cursor(tints.background));
    let row = |words: &str| {
        (0..area.height)
            .find(|y| {
                let line: String = (0..area.width).map(|x| buffer[(x, *y)].symbol()).collect();
                line.contains(words)
            })
            .expect("the words are on screen")
    };
    let washed = |y: u16| (0..area.width).any(|x| buffer[(x, y)].bg == wash);

    assert!(washed(row("It is now: config refuses it.")));
    assert!(!washed(row("Should an unknown name be an error instead?")));
}

#[test]
fn the_line_that_only_says_who_reviewed_is_not_somewhere_the_cursor_stops() {
    let mut details = details();
    details.timeline.clear();
    details.threads.truncate(1);
    details.threads[0].review = None;
    let mut page = page();
    page.load(details);
    let _ = screen(&mut page, 120, 52);

    page.run(Action::Next);
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
    assert!(page.status().contains("· 3/4"));
    page.run(Action::Previous);
    assert_eq!(page.thread(), None);
    assert!(page.status().contains("· 1/4"));
}

#[test]
fn a_comment_on_the_timeline_is_the_viewers_to_change_only_if_they_wrote_it() {
    let mut details = details();
    details.timeline = vec![Activity::Comment(comment("IC_1", "alice", "Looks good.", 1))];
    let mut page = page();
    page.load(details);
    page.sign("alice");
    let _ = screen(&mut page, 120, 52);
    assert_eq!(page.own(), None);

    page.run(Action::Next);
    let own = Own { id: "IC_1".to_owned(), threaded: false, body: "Looks good.".to_owned() };
    assert_eq!(page.own(), Some(own));

    page.sign("bob");
    assert_eq!(page.own(), None);
}

fn found(page: &mut Conversation, words: &str) -> (u16, u16, Buffer) {
    let area = Rect::new(0, 0, 120, 52);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    let place = (0..area.height).find_map(|y| {
        let row: Vec<&str> = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
        let text = row.concat();
        let before = text.find(words).map(|at| text[..at].chars().count())?;
        Some((u16::try_from(before).expect("a column on screen"), y))
    });
    let (x, y) = place.expect("the words are drawn");

    (x, y, buffer)
}

#[test]
fn a_forge_that_cannot_resolve_threads_draws_no_resolve_button() {
    let mut page = loaded();
    page.support(Features::all().without(Feature::ResolveThreads));
    let drawn = screen(&mut page, 120, 52);
    let (x, y, _) = found(&mut page, "Reply…");

    assert!(!drawn.contains("Resolve conversation"));
    assert_eq!(page.click(x, y), Some(Action::Reply));
}

#[test]
fn a_forge_without_drafts_or_reopening_offers_neither() {
    let limited = Features::all().without(Feature::Drafts).without(Feature::Reopen);
    let offered = |state: State| {
        let mut page = standing_as(state, details());
        page.support(limited.clone());
        page.run(Action::Bottom);
        screen(&mut page, 120, 60)
    };
    let (open, closed) = (offered(State::Open), offered(State::Closed));

    assert!(open.contains(" Merge pull request "));
    assert!(!open.contains("Convert to draft"));
    assert!(!closed.contains("Reopen pull request"));
}

#[test]
fn the_button_under_the_mouse_is_lit_and_a_click_on_it_presses_it_for_its_thread() {
    let mut page = loaded();
    let (x, y, plain) = found(&mut page, "Resolve conversation");
    page.hover(x, y);
    let (_, _, lit) = found(&mut page, "Resolve conversation");

    assert_ne!(plain[(x, y)].bg, lit[(x, y)].bg);
    assert_eq!(plain[(x + 40, y)].bg, lit[(x + 40, y)].bg);
    assert_eq!(page.click(x, y), Some(Action::Resolve));
    assert_eq!(page.thread().map(|thread| thread.id.as_str()), Some("T_1"));
}

#[test]
fn a_click_in_the_reply_field_asks_to_reply_and_a_click_elsewhere_asks_nothing() {
    let mut page = loaded();
    let (x, y, _) = found(&mut page, "Reply…");

    assert_eq!(page.click(x + 20, y), Some(Action::Reply));
    assert_eq!(page.click(x, y - 3), None);
}

#[test]
fn resolving_a_thread_shuts_it_to_one_line_at_once_and_opening_it_again_unfolds_it() {
    let mut page = on_the_first_thread();
    page.resolve("T_1", true);
    let shut = screen(&mut page, 120, 52);
    page.resolve("T_1", false);
    let open = screen(&mut page, 120, 52);

    assert!(shut.contains("Resolved · 2 comments"));
    assert!(!shut.contains("Should an unknown name be an error instead?"));
    assert_eq!(page.thread().map(|thread| thread.resolved), Some(false));
    assert!(open.contains("Should an unknown name be an error instead?"));
    assert!(open.contains(" Resolve conversation "));
}

#[test]
fn the_reply_field_and_the_resolve_button_name_the_keys_that_press_them() {
    let mut page = loaded();
    page.label(Keys {
        reply: "r".to_owned(),
        resolve: "R".to_owned(),
        merge: "M".to_owned(),
        bypass: "b".to_owned(),
    });
    let drawn = screen(&mut page, 120, 52);
    let field = drawn.lines().find(|row| row.contains("Reply…")).expect("a reply field");
    let button = drawn.lines().find(|row| row.contains("Resolve conversation")).expect("a button");

    assert!(field.trim_end_matches(['│', ' ', '▐']).ends_with(" r"));
    assert!(button.contains("Resolve conversation   R"));
}

fn quoted(presentation: Presentation) -> (String, Buffer) {
    let mut page = loaded();
    page.present(presentation);
    let (_, y, buffer) = found(&mut page, "let theme = themes::get");
    let row: Vec<&str> = (0..120).map(|column| buffer[(column, y)].symbol()).collect();
    let text = row.concat();
    let start = text.find('│').and_then(|rail| text[rail + 3..].find('│').map(|at| rail + 3 + at));
    let inside = &text[start.expect("a box") + 3..];
    let before = inside.find("let theme").expect("the code");

    (inside[..before].to_owned(), buffer)
}

#[test]
fn an_excerpt_is_drawn_the_way_the_diff_is_set_to_be_drawn() {
    let plain = Presentation::default();
    let signs = Presentation { indicators: Indicators::Signs, ..plain };
    let bars = Presentation { indicators: Indicators::Bars, ..plain };
    let unnumbered = Presentation { line_numbers: false, ..signs };

    assert_eq!(quoted(plain).0, "   38     ");
    assert_eq!(quoted(signs).0, "   38 +    ");
    assert_eq!(quoted(bars).0, "   38 ▎    ");
    assert_eq!(quoted(unnumbered).0, "  +    ");
}

#[test]
fn an_excerpt_is_tinted_only_when_the_diff_is_and_its_code_is_highlighted() {
    let mut page = loaded();
    let (x, y, tinted) = found(&mut page, "let theme = themes::get");
    page.present(Presentation { backgrounds: false, ..Presentation::default() });
    let (_, _, bare) = found(&mut page, "let theme = themes::get");

    assert_ne!(tinted[(x, y)].bg, bare[(x, y)].bg);
    assert_ne!(tinted[(x, y)].fg, tinted[(x + 4, y)].fg);
}

fn standing_as(state: State, details: Details) -> Conversation {
    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let mut page =
        Conversation::new(repository, PullRequest { state, ..pull_request() }, Colors::default());
    page.label(Keys { merge: "M".to_owned(), bypass: "b".to_owned(), ..Keys::default() });
    page.load(details);

    page
}

#[test]
fn the_merge_box_offers_what_fits_where_the_pull_request_stands() {
    let offered = |state: State| {
        let mut page = standing_as(state, details());
        page.run(Action::Bottom);
        screen(&mut page, 120, 60)
    };
    let (open, draft) = (offered(State::Open), offered(State::Draft));
    let (closed, merged) = (offered(State::Closed), offered(State::Merged));

    assert!(open.contains(" Merge pull request   M    Close pull request "));
    assert!(draft.contains(" Ready for review   M    Close pull request "));
    assert!(closed.contains(" Reopen pull request   M"));
    assert!(!closed.contains("Close pull request"));
    assert!(!merged.contains("pull request   M"));
}

#[test]
fn a_click_on_the_merge_boxes_buttons_asks_to_merge_or_to_close() {
    let mut page = standing_as(State::Open, details());
    page.run(Action::Bottom);
    let _ = screen(&mut page, 120, 60);
    let area = Rect::new(0, 0, 120, 60);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    let place = |words: &str| {
        (0..60).find_map(|y| {
            let row: Vec<&str> = (0..120).map(|x| buffer[(x, y)].symbol()).collect();
            let text = row.concat();
            let before = text.find(words).map(|at| text[..at].chars().count())?;
            Some((u16::try_from(before).expect("a column on screen"), y))
        })
    };
    let (merge, row) = place("Merge pull request").expect("a merge button");
    let (close, _) = place("Close pull request").expect("a close button");

    assert_eq!(page.click(merge, row), Some(Action::Merge));
    assert_eq!(page.click(close, row), Some(Action::Close));
    assert_eq!(page.click(merge + 24, row), None);
}

#[test]
fn where_the_pull_request_stands_follows_what_github_last_said() {
    let landed = Details { state: Some(State::Merged), ..details() };
    let mut page = standing_as(State::Open, landed);

    assert_eq!(page.pull_request().state, State::Merged);
    assert!(screen(&mut page, 120, 12).contains("Merged"));
}

#[test]
fn auto_merge_that_is_on_is_said_in_the_merge_box() {
    let queued = Details { auto_merge: Some(MergeMethod::Squash), ..details() };
    let mut page = standing_as(State::Open, queued);
    page.run(Action::Bottom);

    let drawn = screen(&mut page, 120, 60);

    assert!(drawn.contains("Auto-merge is on"));
    assert!(drawn.contains("It will be merged squashed once its requirements are met."));
    assert!(drawn.contains(" Disable auto-merge   M"));
}

fn blocked() -> Details {
    Details {
        readiness: Readiness::Blocked,
        auto_merge_allowed: true,
        merge_methods: vec![MergeMethod::Squash],
        ..details()
    }
}

fn awaiting_review(details: Details) -> Conversation {
    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let standing = Standing {
        review_decision: Some(ReviewDecision::ReviewRequired),
        ..pull_request().standing.expect("a standing")
    };
    let waiting = PullRequest { standing: Some(standing), ..pull_request() };
    let mut page = Conversation::new(repository, waiting, Colors::default());
    page.label(Keys { merge: "M".to_owned(), bypass: "b".to_owned(), ..Keys::default() });
    page.load(details);
    page.run(Action::Bottom);

    page
}

#[test]
fn a_blocked_pull_request_says_what_blocks_it_and_offers_auto_merge() {
    let mut page = awaiting_review(blocked());
    let drawn = screen(&mut page, 120, 60);

    assert!(drawn.contains("Review required"));
    assert!(drawn.contains("Merging is blocked"));
    assert!(drawn.contains("An approving review is required by reviewers with write access."));
    assert!(drawn.contains(" Enable auto-merge (squash)   M    Close pull request "));
    assert!(drawn.contains("Still in progress? Convert to draft"));
    assert!(!drawn.contains("bypass rules"));
    assert_eq!(page.landing_as(), Landing::Queue);
    assert!(!page.mergeable());
}

#[test]
fn someone_who_may_bypass_the_rules_ticks_a_box_to_merge_anyway() {
    let mut page = awaiting_review(Details { can_bypass: true, ..blocked() });
    let waiting = screen(&mut page, 120, 60);
    page.run(Action::Bypass);
    let bypassing = screen(&mut page, 120, 60);

    assert!(
        waiting.contains("[ ] Merge without waiting for requirements to be met (bypass rules)")
    );
    assert!(waiting.contains(" Enable auto-merge (squash) "));
    assert!(bypassing.contains("[x] Merge without waiting"));
    assert!(bypassing.contains(" Bypass rules and merge (squash)   M"));
    assert_eq!(page.landing_as(), Landing::Bypass);
    assert!(page.mergeable());

    page.run(Action::Bypass);

    assert_eq!(page.landing_as(), Landing::Queue);
}

#[test]
fn the_box_cannot_be_ticked_by_someone_the_rules_hold() {
    let mut page = awaiting_review(blocked());
    page.run(Action::Bypass);

    assert_eq!(page.landing_as(), Landing::Queue);
}

#[test]
fn a_click_ticks_the_bypass_box_and_another_asks_for_a_draft() {
    let mut page = awaiting_review(Details { can_bypass: true, ..blocked() });
    let _ = screen(&mut page, 120, 60);
    let area = Rect::new(0, 0, 120, 60);
    let mut buffer = Buffer::empty(area);
    page.render(area, &mut buffer);
    let place = |words: &str| {
        (0..60).find_map(|y| {
            let row: Vec<&str> = (0..120).map(|x| buffer[(x, y)].symbol()).collect();
            let text = row.concat();
            let before = text.find(words).map(|at| text[..at].chars().count())?;
            Some((u16::try_from(before).expect("a column on screen"), y))
        })
    };
    let (tick, ticked) = place("[ ] Merge without").expect("a bypass box");
    let (draft, drafted) = place("Convert to draft").expect("a draft link");

    assert_eq!(page.click(tick, ticked), Some(Action::Bypass));
    assert_eq!(page.click(draft, drafted), Some(Action::Draft));
    assert_eq!(page.click(draft - 3, drafted), None);
}
