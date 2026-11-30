//! That a pull request's commits are listed under their days, and that the cursor walks them.

use glean::model::{Branch, CheckState, Commit, PullRequest, Repository, State};
use glean::page::Action;
use glean::ui::{Colors, Commits, Heading, Tab};
use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

fn at(text: &str) -> Timestamp {
    text.parse().expect("the test spells its time right")
}

fn heading() -> Heading {
    Heading {
        repository: Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() },
        pull_request: PullRequest {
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
        },
        viewer: None,
        commits: Some(3),
        checks: Some(4),
        colors: Colors::default(),
    }
}

fn commit(id: &str, headline: &str, created: &str, checks: Option<CheckState>) -> Commit {
    Commit {
        id: id.to_owned(),
        headline: headline.to_owned(),
        author: "alice".to_owned(),
        created: at(created),
        checks,
    }
}

fn listed() -> Commits {
    let mut commits = Commits::new(heading());
    commits.list(
        heading(),
        vec![
            commit("1111111aaaa", "Count the total", "2026-11-24T12:00:00Z", None),
            commit(
                "2222222bbbb",
                "Show the total",
                "2026-11-24T12:30:00Z",
                Some(CheckState::Failed),
            ),
            commit(
                "3333333cccc",
                "Name the total",
                "2026-11-26T12:00:00Z",
                Some(CheckState::Passed),
            ),
        ],
    );
    commits.at(at("2026-11-29T12:00:00Z"));

    commits
}

fn screen(commits: &mut Commits, width: u16, height: u16) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    commits.render(area, &mut buffer);
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn commits_are_listed_oldest_first_under_the_day_they_were_made() {
    insta::assert_snapshot!(screen(&mut listed(), 80, 22));
}

#[test]
fn the_cursor_walks_the_commits_and_stops_at_either_end() {
    let mut commits = listed();
    assert_eq!(
        commits.selected().map(|(index, commit)| (index, commit.id.as_str())),
        Some((0, "1111111aaaa"))
    );

    commits.run(Action::Previous);
    assert_eq!(commits.selected().map(|(index, _)| index), Some(0));
    commits.run(Action::Next);
    commits.run(Action::Next);
    commits.run(Action::Next);
    assert_eq!(commits.selected().map(|(index, _)| index), Some(2));
    assert_eq!(commits.status(), "commit 3/3");

    commits.run(Action::Top);
    assert_eq!(commits.selected().map(|(index, _)| index), Some(0));
    commits.run(Action::Bottom);
    assert_eq!(commits.selected().map(|(index, _)| index), Some(2));
}

#[test]
fn a_click_on_a_commit_puts_the_cursor_on_it_and_one_on_a_tab_names_the_tab() {
    let mut commits = listed();
    let _ = screen(&mut commits, 80, 22);

    assert!(commits.click(10, 14));
    assert_eq!(commits.selected().map(|(index, _)| index), Some(1));
    assert!(!commits.click(10, 9));
    assert_eq!(commits.tab_at(6, 5), Some(Tab::Conversation));
}

#[test]
fn a_list_too_short_for_its_commits_follows_the_cursor() {
    let mut commits = listed();
    commits.run(Action::Bottom);
    let drawn = screen(&mut commits, 80, 13);

    assert!(drawn.contains("Name the total"), "{drawn}");
    assert!(!drawn.contains("Count the total"), "{drawn}");
}

#[test]
fn a_pull_request_with_no_commits_says_so() {
    let mut commits = Commits::new(heading());

    assert_eq!(commits.status(), "no commits");
    assert!(commits.is_empty());
    assert!(screen(&mut commits, 80, 12).contains("No commits yet"));
}

#[test]
fn tab_goes_round_the_tabs_and_shift_tab_goes_back() {
    assert_eq!(Tab::Conversation.turned(true), Tab::Commits);
    assert_eq!(Tab::Commits.turned(true), Tab::Checks);
    assert_eq!(Tab::Checks.turned(true), Tab::Files);
    assert_eq!(Tab::Files.turned(true), Tab::Conversation);
    assert_eq!(Tab::Conversation.turned(false), Tab::Files);
}
