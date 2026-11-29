//! That the list of pull requests draws each one on two lines, and that the cursor moves through them.

use glean::command::Command;
use glean::config::Labels;
use glean::model::{
    Branch, CheckState, Counts, Filter, Label, Mergeability, PullRequest, Repository,
    ReviewDecision, Standing, State,
};
use glean::ui::{Colors, Listing};
use hue::Rgb;
use jiff::{SignedDuration, Timestamp};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::widgets::Widget;
use sift::theme::TokyoNight;

fn now() -> Timestamp {
    "2026-11-27T12:00:00Z".parse().expect("the test spells its moment right")
}

fn opened(number: u64, title: &str, author: &str, days: i64) -> PullRequest {
    PullRequest {
        id: format!("PR_{number}"),
        number,
        url: format!("https://github.com/MSILycanthropy/sift/pull/{number}"),
        title: title.to_owned(),
        author: author.to_owned(),
        state: State::Open,
        base: Branch { name: "main".to_owned(), commit: String::new() },
        head: Branch { name: format!("branch-{number}"), commit: String::new() },
        created: now() - SignedDuration::from_hours(24 * days),
        updated: now(),
        labels: Vec::new(),
        comments: 0,
        standing: None,
    }
}

fn standing(review: ReviewDecision, checks: CheckState, added: usize, removed: usize) -> Standing {
    Standing {
        review_decision: Some(review),
        checks: Some(checks),
        mergeability: Mergeability::Clean,
        requested_reviewers: Vec::new(),
        added,
        removed,
        changed_files: 1,
    }
}

fn fixtures() -> Vec<PullRequest> {
    vec![
        PullRequest {
            labels: vec![
                Label { name: "syntax".to_owned(), color: Rgb::new(0x1d, 0x76, 0xdb) },
                Label { name: "breaking".to_owned(), color: Rgb::new(0xd7, 0x3a, 0x4a) },
            ],
            comments: 7,
            standing: Some(standing(ReviewDecision::Approved, CheckState::Passed, 318, 204)),
            ..opened(42, "Highlight with lumis, its themes, and no SQL", "alice", 3)
        },
        PullRequest {
            comments: 12,
            standing: Some(standing(ReviewDecision::ChangesRequested, CheckState::Failed, 96, 41)),
            ..opened(39, "Pair by similarity, not position", "bob", 8)
        },
        PullRequest { state: State::Draft, ..opened(38, "Watch the worktree", "carol", 9) },
        PullRequest {
            state: State::Merged,
            standing: Some(standing(ReviewDecision::ReviewRequired, CheckState::Running, 140, 9)),
            ..opened(35, "Read the terminal's own palette", "dave", 15)
        },
    ]
}

fn listing() -> Listing {
    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let mut listing = Listing::new(repository, Filter::Open, Colors::default());
    listing.at(now());

    listing
}

fn listed() -> Listing {
    let mut listing = listing();
    listing.list(Filter::Open, fixtures());

    listing
}

fn buffer(listing: &mut Listing, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    listing.render(area, &mut buffer);

    buffer
}

fn screen(listing: &mut Listing, width: u16, height: u16) -> String {
    let buffer = buffer(listing, width, height);
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn numbers(listing: &Listing) -> Option<u64> {
    listing.selected().map(|pull_request| pull_request.number)
}

#[test]
fn each_pull_request_takes_two_lines_with_its_standing_at_the_right() {
    insta::assert_snapshot!(screen(&mut listed(), 100, 18));
}

#[test]
fn a_row_whose_standing_is_on_its_way_holds_its_place_with_bars() {
    let mut listing = listing();
    listing.list(
        Filter::Open,
        fixtures().into_iter().map(|row| PullRequest { standing: None, ..row }).collect(),
    );

    insta::assert_snapshot!(screen(&mut listing, 100, 12));
}

#[test]
fn once_standings_have_stopped_coming_the_bars_go() {
    let mut listing = listing();
    listing.list(
        Filter::Open,
        fixtures().into_iter().map(|row| PullRequest { standing: None, ..row }).collect(),
    );
    listing.settle(Filter::Open);

    insta::assert_snapshot!(screen(&mut listing, 100, 12));
}

#[test]
fn a_glow_sweeps_across_the_bars_and_comes_round_again() {
    let mut listing = listing();
    listing.list(Filter::Open, vec![opened(7, "Still on its way", "alice", 1)]);
    let mut shades = |after: i64| {
        listing.at(now() + SignedDuration::from_millis(after));
        let buffer = buffer(&mut listing, 100, 8);
        (0..100).map(|x| buffer[(x, 5)].fg).collect::<Vec<Color>>()
    };
    let start = shades(0);
    let sweeping: Vec<Vec<Color>> = (1..8).map(|step| shades(step * 250)).collect();
    let around = shades(2_000);

    assert!(sweeping.iter().any(|shades| *shades != start));
    assert_eq!(start, around);
}

#[test]
fn a_list_is_waiting_until_its_rows_and_every_standing_have_come() {
    let mut listing = listing();
    assert!(listing.waiting());

    listing.list(Filter::Open, vec![opened(7, "Still on its way", "alice", 1)]);
    assert!(listing.waiting());

    listing.stand("PR_7", &standing(ReviewDecision::Approved, CheckState::Passed, 1, 1));
    assert!(!listing.waiting());
}

#[test]
fn a_standing_that_arrives_later_fills_in_its_own_row() {
    let mut listing = listed();
    listing.stand("PR_38", &standing(ReviewDecision::Approved, CheckState::Pending, 57, 12));

    insta::assert_snapshot!(screen(&mut listing, 100, 12));
}

#[test]
fn labels_are_dots_after_the_title_and_named_only_under_the_cursor() {
    let mut listing = listing();
    let mut rows = fixtures();
    rows[1].labels = rows[0].labels.clone();
    listing.list(Filter::Open, rows);

    insta::assert_snapshot!(screen(&mut listing, 100, 12));
}

fn labelled(names: &[&str]) -> Listing {
    let labels = names
        .iter()
        .map(|name| Label { name: (*name).to_owned(), color: Rgb::new(0x1d, 0x76, 0xdb) })
        .collect();
    let mut listing = listing();
    listing.list(
        Filter::Open,
        vec![
            PullRequest { labels, ..opened(7, "Plenty of labels", "alice", 1) },
            opened(6, "None at all", "bob", 2),
        ],
    );
    listing.settle(Filter::Open);

    listing
}

const MANY: [&str; 7] = [
    "Type: Breaking Change",
    "Status: Design Needed",
    "Status: Controversial",
    "ui",
    "docs",
    "good first issue",
    "help wanted",
];

#[test]
fn names_that_do_not_fit_under_the_cursor_are_counted_in_a_pill_of_their_own() {
    insta::assert_snapshot!(screen(&mut labelled(&MANY), 100, 11));
}

#[test]
fn more_labels_than_there_are_dots_for_are_counted_after_the_dots() {
    let mut listing = labelled(&MANY);
    listing.run(Command::Next);

    insta::assert_snapshot!(screen(&mut listing, 100, 11));
}

#[test]
fn asked_for_names_every_row_spells_its_labels_out_in_a_capped_width() {
    let mut listing = labelled(&MANY);
    listing.label(Labels::Names);
    listing.run(Command::Next);

    insta::assert_snapshot!(screen(&mut listing, 100, 11));
}

#[test]
fn asked_to_hide_labels_no_row_shows_any() {
    let mut listing = labelled(&MANY);
    listing.label(Labels::Hidden);

    insta::assert_snapshot!(screen(&mut listing, 100, 11));
}

#[test]
fn a_terminal_too_narrow_for_the_standing_gives_the_whole_row_to_the_title() {
    insta::assert_snapshot!(screen(&mut listed(), 60, 12));
}

#[test]
fn a_title_too_long_for_its_room_is_cut_with_an_ellipsis() {
    let mut listing = listing();
    listing.list(
        Filter::Open,
        vec![opened(
            7,
            "A title that goes on for a good deal longer than any row of the list has room for",
            "alice",
            1,
        )],
    );

    insta::assert_snapshot!(screen(&mut listing, 80, 8));
}

#[test]
fn a_list_still_on_its_way_holds_its_rows_places_with_bars() {
    insta::assert_snapshot!(screen(&mut listing(), 60, 7));
}

#[test]
fn a_filter_nothing_matches_says_so() {
    let mut listing = listing();
    listing.list(Filter::Open, Vec::new());

    insta::assert_snapshot!(screen(&mut listing, 60, 7));
}

#[test]
fn a_list_that_failed_to_load_shows_the_reason() {
    let mut listing = listing();
    let kept = listing.fail(Filter::Open, "GitHub refused the token: run `gh auth login` again");
    assert_eq!(kept, None);

    insta::assert_snapshot!(screen(&mut listing, 60, 7));
}

#[test]
fn the_cursor_starts_on_the_first_row_and_washes_both_its_lines() {
    let mut listing = listed();
    let buffer = buffer(&mut listing, 100, 18);
    let wash = Color::from(TokyoNight::TINTS.under_cursor(TokyoNight::TINTS.background));
    let washed: Vec<u16> = (0..18).filter(|y| buffer[(50, *y)].bg == wash).collect();

    assert_eq!(washed, [5, 6]);
    assert_eq!(buffer[(1, 5)].symbol(), "▌");
}

#[test]
fn each_state_has_a_colour_of_its_own_and_merged_is_not_one_of_sifts() {
    let colors = Colors::default();
    let buffer = buffer(&mut listed(), 100, 18);
    let glyphs: Vec<Color> = [5, 11, 14].into_iter().map(|y| buffer[(3, y)].fg).collect();

    assert_eq!(
        glyphs,
        [
            Color::from(colors.tints.added_text),
            Color::from(colors.tints.muted),
            Color::from(colors.merged),
        ]
    );
}

#[test]
fn the_cursor_stops_at_either_end_of_the_list() {
    let mut listing = listed();
    listing.run(Command::Previous);
    assert_eq!(numbers(&listing), Some(42));

    listing.repeated(Command::Next, Some(9));
    assert_eq!(numbers(&listing), Some(35));

    listing.run(Command::Top);
    assert_eq!(numbers(&listing), Some(42));

    listing.run(Command::Bottom);
    assert_eq!(numbers(&listing), Some(35));
}

#[test]
fn the_view_follows_the_cursor_a_whole_row_at_a_time() {
    let mut listing = listed();
    listing.run(Command::Bottom);

    insta::assert_snapshot!(screen(&mut listing, 100, 10));
}

#[test]
fn half_a_page_moves_by_half_the_rows_on_screen() {
    let mut listing = listed();
    let _ = screen(&mut listing, 100, 16);
    listing.run(Command::HalfPageDown);

    assert_eq!(numbers(&listing), Some(38));
}

#[test]
fn a_reloaded_list_keeps_the_cursor_on_the_pull_request_it_was_on() {
    let mut listing = listed();
    listing.repeated(Command::Next, Some(2));
    let mut reloaded = fixtures();
    reloaded.insert(0, opened(50, "Something new", "erin", 0));
    listing.list(Filter::Open, reloaded);

    assert_eq!(numbers(&listing), Some(38));
    assert_eq!(listing.status(), "Open · 4/5");
}

fn counts() -> Counts {
    Counts { open: 4, mine: 1, review_requested: 0, drafts: 1, closed: 137 }
}

fn awaited(number: u64, title: &str, author: &str, reviewers: &[&str]) -> PullRequest {
    let standing = Standing {
        requested_reviewers: reviewers.iter().map(|reviewer| (*reviewer).to_owned()).collect(),
        ..standing(ReviewDecision::ReviewRequired, CheckState::Passed, 10, 2)
    };

    PullRequest { standing: Some(standing), ..opened(number, title, author, 2) }
}

#[test]
fn the_second_line_ends_with_who_a_pull_request_is_waiting_on_and_whether_it_conflicts() {
    let mut listing = listing();
    listing.sign("hubot");
    let mut conflicting = awaited(4, "Waiting on nobody, but it conflicts", "dave", &[]);
    if let Some(standing) = &mut conflicting.standing {
        standing.mergeability = Mergeability::Conflicting;
    }
    listing.list(
        Filter::Open,
        vec![
            awaited(1, "Waiting on the reader", "alice", &["hubot"]),
            awaited(2, "Waiting on others, and the reader's own", "hubot", &["bob", "carol"]),
            awaited(3, "Waiting on more than there is room to name", "erin", &["a", "b", "c", "d"]),
            conflicting,
        ],
    );
    listing.run(Command::Bottom);

    insta::assert_snapshot!(screen(&mut listing, 100, 17));
}

#[test]
fn waiting_on_the_reader_is_picked_out_and_conflicts_are_red() {
    let mut listing = listing();
    listing.sign("hubot");
    let mut conflicting = awaited(2, "Conflicts", "dave", &[]);
    if let Some(standing) = &mut conflicting.standing {
        standing.mergeability = Mergeability::Conflicting;
    }
    listing.list(Filter::Open, vec![awaited(1, "Waiting", "alice", &["hubot"]), conflicting]);
    let buffer = buffer(&mut listing, 100, 12);
    let colour_of = |words: &str, y: u16| {
        let row: String = (0..100).map(|x| buffer[(x, y)].symbol()).collect();
        let at =
            row.find(words).map(|byte| row[..byte].chars().count()).expect("the note is drawn");
        buffer[(u16::try_from(at).expect("the note is on screen"), y)].fg
    };

    assert_eq!(colour_of("waiting on you", 6), Color::from(TokyoNight::TINTS.attention));
    assert_eq!(colour_of("conflicts", 9), Color::from(TokyoNight::TINTS.removed_text));
}

#[test]
fn a_pull_request_that_is_not_open_says_nothing_of_who_it_waits_on() {
    let mut listing = listing();
    let merged = PullRequest { state: State::Merged, ..awaited(1, "Merged", "alice", &["bob"]) };
    let draft = PullRequest { state: State::Draft, ..awaited(2, "Draft", "alice", &["bob"]) };
    listing.list(Filter::Open, vec![merged, draft]);

    assert!(!screen(&mut listing, 100, 12).contains("waiting on"));
}

#[test]
fn each_tab_carries_how_many_pull_requests_it_holds() {
    let mut listing = listed();
    listing.count(counts());

    insta::assert_snapshot!(screen(&mut listing, 100, 8));
}

#[test]
fn a_filter_holding_more_than_are_listed_says_how_many_of_them_are() {
    let mut listing = listed();
    listing.count(Counts { open: 60, ..counts() });

    insta::assert_snapshot!(screen(&mut listing, 100, 4));
}

#[test]
fn the_next_filter_moves_the_pill_along_and_wraps_at_either_end() {
    let mut listing = listed();
    listing.run(Command::NextFilter);
    assert_eq!(listing.filter(), Filter::Mine);

    listing.run(Command::PreviousFilter);
    listing.run(Command::PreviousFilter);
    assert_eq!(listing.filter(), Filter::Closed);

    listing.run(Command::NextFilter);
    assert_eq!(listing.filter(), Filter::Open);
}

#[test]
fn a_list_offers_only_the_filters_its_forge_has() {
    let mut listing = listed();
    listing.offer(&[Filter::Open, Filter::Closed]);
    let drawn = screen(&mut listing, 100, 10);

    assert!(drawn.contains("Open"));
    assert!(drawn.contains("Closed"));
    assert!(!drawn.contains("Review requested"));
    assert!(!drawn.contains("Drafts"));

    listing.run(Command::NextFilter);
    assert_eq!(listing.filter(), Filter::Closed);

    listing.run(Command::NextFilter);
    assert_eq!(listing.filter(), Filter::Open);
}

#[test]
fn a_list_started_on_a_filter_its_forge_lacks_shows_the_first_it_has() {
    let mut listing = listed();
    listing.run(Command::NextFilter);
    listing.offer(&[Filter::Open, Filter::Closed]);

    assert_eq!(listing.filter(), Filter::Open);
}

#[test]
fn a_filter_not_yet_answered_holds_its_rows_places_with_bars() {
    let mut listing = listed();
    listing.run(Command::NextFilter);

    assert!(listing.waiting());
    insta::assert_snapshot!(screen(&mut listing, 100, 10));
}

#[test]
fn a_filter_counted_as_holding_nothing_says_so_without_being_asked_for() {
    let mut listing = listed();
    listing.count(counts());
    listing.repeated(Command::NextFilter, Some(2));

    assert!(listing.holds_nothing(Filter::ReviewRequested));
    assert!(!listing.holds_nothing(Filter::Mine));
    assert!(!listing.waiting());
    insta::assert_snapshot!(screen(&mut listing, 100, 9));
}

#[test]
fn a_filter_counted_empty_that_later_fills_goes_back_to_waiting_for_its_rows() {
    let mut listing = listed();
    listing.count(counts());
    listing.repeated(Command::NextFilter, Some(2));
    assert!(!listing.waiting());

    listing.count(Counts { review_requested: 2, ..counts() });
    assert!(listing.waiting());
    assert!(!listing.holds_nothing(Filter::ReviewRequested));
}

#[test]
fn a_filter_already_answered_is_not_set_waiting_by_a_count() {
    let mut listing = listed();
    listing.list(Filter::Mine, Vec::new());
    listing.run(Command::NextFilter);
    listing.count(counts());

    assert!(!listing.waiting());
}

#[test]
fn until_the_counts_arrive_no_filter_is_taken_to_hold_nothing() {
    assert!(!listed().holds_nothing(Filter::ReviewRequested));
}

#[test]
fn each_filter_keeps_its_own_rows_and_its_own_cursor() {
    let mut listing = listed();
    listing.run(Command::Bottom);
    listing.run(Command::NextFilter);
    listing.list(Filter::Mine, vec![opened(9, "Only mine", "me", 1)]);
    assert_eq!(numbers(&listing), Some(9));
    assert_eq!(listing.status(), "Mine · 1/1");

    listing.run(Command::PreviousFilter);
    assert_eq!(numbers(&listing), Some(35));
}

#[test]
fn an_answer_for_a_filter_no_longer_on_screen_lands_in_its_own_rows() {
    let mut listing = listing();
    listing.run(Command::NextFilter);
    listing.list(Filter::Open, fixtures());
    assert_eq!(numbers(&listing), None);

    listing.run(Command::PreviousFilter);
    assert_eq!(numbers(&listing), Some(42));
}

#[test]
fn a_filter_listed_again_keeps_the_standing_it_knew_until_the_new_one_lands() {
    let mut listing = listed();
    listing.list(
        Filter::Open,
        fixtures().into_iter().map(|row| PullRequest { standing: None, ..row }).collect(),
    );

    let known = listing.selected().and_then(|selected| selected.standing.clone());
    assert_eq!(known, fixtures()[0].standing);
}

#[test]
fn a_standing_reaches_its_pull_request_in_every_filter_that_lists_it() {
    let mut listing = listing();
    listing.list(Filter::Open, vec![opened(7, "In both", "me", 1)]);
    listing.list(Filter::Mine, vec![opened(7, "In both", "me", 1)]);
    listing.stand("PR_7", &standing(ReviewDecision::Approved, CheckState::Passed, 1, 1));
    assert!(!listing.waiting());

    listing.run(Command::NextFilter);
    assert!(!listing.waiting());
}

#[test]
fn a_refresh_that_fails_keeps_the_rows_and_hands_the_reason_back() {
    let mut listing = listed();
    let kept = listing.fail(Filter::Open, "GitHub answered 502");

    assert_eq!(kept.as_deref(), Some("GitHub answered 502"));
    assert_eq!(numbers(&listing), Some(42));
}

fn many(from: u64, to: u64) -> Vec<PullRequest> {
    (from..=to)
        .map(|number| opened(number, &format!("Pull request {number}"), "alice", 1))
        .collect()
}

fn paged() -> Listing {
    let mut listing = listing();
    listing.list(Filter::Open, many(1, 20));
    listing.continues(Filter::Open, true);
    listing.settle(Filter::Open);

    listing
}

#[test]
fn more_is_wanted_once_the_cursor_nears_the_end_of_a_filter_that_holds_more() {
    let mut listing = paged();
    assert!(!listing.wants_more());

    listing.repeated(Command::Next, Some(13));
    assert!(!listing.wants_more());

    listing.run(Command::Next);
    assert!(listing.wants_more());
}

#[test]
fn a_filter_with_nothing_after_its_rows_never_wants_more() {
    let mut listing = paged();
    listing.continues(Filter::Open, false);
    listing.run(Command::Bottom);

    assert!(!listing.wants_more());
}

#[test]
fn the_rows_still_to_come_hold_their_place_under_the_last_one() {
    let mut listing = paged();
    listing.run(Command::Bottom);
    let _ = screen(&mut listing, 100, 14);
    listing.run(Command::Bottom);

    assert!(listing.waiting());
    insta::assert_snapshot!(screen(&mut listing, 100, 17));
}

#[test]
fn the_next_page_goes_after_the_rows_there_are_and_skips_any_already_listed() {
    let mut listing = paged();
    listing.run(Command::Bottom);
    listing.extend(Filter::Open, many(19, 30));

    assert_eq!(listing.listed(Filter::Open), 30);
    assert_eq!(numbers(&listing), Some(20));

    listing.run(Command::Bottom);
    assert_eq!(numbers(&listing), Some(30));
}

#[test]
fn the_position_is_counted_against_all_the_filter_holds_once_that_is_known() {
    let mut listing = paged();
    assert_eq!(listing.status(), "Open · 1/20");

    listing.count(Counts { open: 43, ..counts() });
    assert_eq!(listing.status(), "Open · 1/43");
}

#[test]
fn a_reload_that_no_longer_lists_the_row_under_the_cursor_keeps_its_place_in_the_list() {
    let mut listing = paged();
    listing.repeated(Command::Next, Some(5));
    listing.list(Filter::Open, many(40, 60));

    assert_eq!(numbers(&listing), Some(45));
}

#[test]
fn a_click_on_a_filters_tab_shows_that_filter() {
    let mut listing = listed();
    let _ = screen(&mut listing, 100, 18);
    listing.click(13, 2);
    assert_eq!(listing.filter(), Filter::Mine);

    listing.click(13, 3);
    assert_eq!(listing.filter(), Filter::Mine);
}

#[test]
fn a_click_on_either_line_of_a_row_puts_the_cursor_on_it() {
    let mut listing = listed();
    let _ = screen(&mut listing, 100, 18);
    listing.click(20, 8);
    assert_eq!(numbers(&listing), Some(39));

    listing.click(20, 12);
    assert_eq!(numbers(&listing), Some(38));

    listing.click(20, 10);
    assert_eq!(numbers(&listing), Some(38));

    listing.click(20, 40);
    assert_eq!(numbers(&listing), Some(38));
}

#[test]
fn a_list_too_small_to_draw_in_does_not_panic() {
    for (width, height) in [(0, 0), (1, 1), (3, 2), (10, 4), (200, 1)] {
        let _ = screen(&mut listed(), width, height);
    }
}
