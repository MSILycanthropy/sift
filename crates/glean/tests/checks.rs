//! That a pull request's checks are listed by workflow with the failures first, and that one opens onto its steps and log.

use glean::forge::Features;
use glean::model::{
    Annotation, Artifact, Branch, Check, CheckState, PullRequest, Repository, Run, Severity, State,
    Step,
};
use glean::page::Action;
use glean::ui::{Checks, Colors, Heading, Wanted};
use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

const LOG: &str = include_str!("fixtures/job.log");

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
        checks: Some(5),
        colors: Colors::default(),
    }
}

fn step(number: u32, name: &str, state: CheckState, started: &str, completed: &str) -> Step {
    Step {
        number,
        name: name.to_owned(),
        state,
        started: Some(at(started)),
        completed: Some(at(completed)),
    }
}

fn check(group: Option<&str>, name: &str, state: CheckState) -> Check {
    Check {
        name: name.to_owned(),
        state,
        group: group.map(str::to_owned),
        run: group.filter(|group| *group == "Continuous Integration").map(|_| Run {
            id: "9".to_owned(),
            number: 6562,
            attempt: 2,
            event: "pull_request".to_owned(),
            actor: Some("alice".to_owned()),
            started: Some(at("2026-11-28T14:32:00Z")),
            updated: Some(at("2026-11-28T14:40:56Z")),
        }),
        started: Some(at("2026-11-28T14:32:21Z")),
        completed: Some(at("2026-11-28T14:33:04Z")),
        ..Check::default()
    }
}

fn failing() -> Check {
    Check {
        job: Some("77".to_owned()),
        url: Some("https://github.com/MSILycanthropy/sift/actions/runs/1/job/77".to_owned()),
        steps: vec![
            step(
                1,
                "Set up job",
                CheckState::Passed,
                "2026-11-28T14:32:21Z",
                "2026-11-28T14:32:22Z",
            ),
            step(
                2,
                "Run actions/checkout@v4",
                CheckState::Passed,
                "2026-11-28T14:32:22Z",
                "2026-11-28T14:32:26Z",
            ),
            step(
                3,
                "Run cargo minimal-versions check",
                CheckState::Failed,
                "2026-11-28T14:32:37Z",
                "2026-11-28T14:33:04Z",
            ),
            step(
                4,
                "Post Run rust-cache",
                CheckState::Skipped,
                "2026-11-28T14:33:04Z",
                "2026-11-28T14:33:04Z",
            ),
            step(
                5,
                "Post Run actions/checkout@v4",
                CheckState::Passed,
                "2026-11-28T14:33:04Z",
                "2026-11-28T14:33:04Z",
            ),
        ],
        annotations: vec![Annotation {
            path: ".github".to_owned(),
            line: 1007,
            title: None,
            message: "Process completed with exit code 1.".to_owned(),
            severity: Severity::Failure,
        }],
        ..check(Some("Continuous Integration"), "Check Minimal Versions", CheckState::Failed)
    }
}

fn ran() -> Vec<Check> {
    vec![
        check(Some("Check Pull Requests"), "check-title", CheckState::Passed),
        check(Some("Continuous Integration"), "Check Typos", CheckState::Passed),
        failing(),
        check(Some("Continuous Integration"), "Prevent Merging", CheckState::Skipped),
        Check {
            summary: Some("94.0% (+0.0%) compared to 988f5a4".to_owned()),
            url: Some("https://app.codecov.io/gh/MSILycanthropy/sift/pull/41".to_owned()),
            ..check(None, "codecov/project", CheckState::Passed)
        },
    ]
}

fn listed() -> Checks {
    let mut checks = Checks::new(heading(), Features::all());
    checks.list(heading(), ran());
    checks.at(at("2026-11-30T14:33:04Z"));
    checks.run(Action::Next);

    checks
}

fn screen(checks: &mut Checks, width: u16, height: u16) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    checks.render(area, &mut buffer);
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn checks_are_listed_by_workflow_with_the_failing_first_and_the_one_under_the_cursor_beside_them() {
    insta::assert_snapshot!(screen(&mut listed(), 120, 24));
}

#[test]
fn the_cursor_starts_on_the_summary_of_the_worst_workflow_and_walks_every_row() {
    let mut checks = Checks::new(heading(), Features::all());
    checks.list(heading(), ran());
    assert_eq!(checks.selected(), None);
    assert_eq!(checks.copied(), Some("Continuous Integration".to_owned()));
    assert_eq!(checks.wanted(), Some("9".to_owned()));

    checks.run(Action::Next);
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Check Minimal Versions"));
    assert_eq!(checks.status(), "check 3/5");

    checks.run(Action::Next);
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Check Typos"));
    checks.run(Action::Top);
    assert_eq!(checks.selected(), None);
    assert_eq!(checks.status(), "5 checks");
    checks.run(Action::Bottom);
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("codecov/project"));
}

#[test]
fn folding_a_workflow_hides_the_checks_under_it_and_leaves_the_cursor_on_the_workflow() {
    let mut checks = listed();
    checks.run(Action::Next);

    checks.fold();
    assert_eq!(checks.selected(), None);
    assert_eq!(checks.copied(), Some("Continuous Integration".to_owned()));
    checks.run(Action::Next);
    assert_eq!(checks.copied(), Some("Check Pull Requests".to_owned()));

    checks.run(Action::Previous);
    assert_eq!(checks.open(), None);
    checks.run(Action::Next);
    checks.run(Action::Next);
    assert_eq!(checks.copied(), Some("Check Minimal Versions".to_owned()));
}

fn matrix() -> Vec<Check> {
    let shard = |name: &str, state: CheckState, started: &str| Check {
        started: Some(at(started)),
        completed: Some(at("2026-11-28T14:40:00Z")),
        ..check(Some("Continuous Integration"), name, state)
    };
    let warned = Check {
        annotations: vec![Annotation {
            path: "spec/billing/edit_spec.rb".to_owned(),
            line: 113,
            title: None,
            message: "Skipped: this test is flaky in CI\nand more".to_owned(),
            severity: Severity::Warning,
        }],
        ..shard("Tests (shard 0)", CheckState::Passed, "2026-11-28T14:33:00Z")
    };

    vec![
        shard("RSpec Results", CheckState::Passed, "2026-11-28T14:39:52Z"),
        warned,
        shard("Tests (shard 1)", CheckState::Failed, "2026-11-28T14:33:01Z"),
        shard("Lint", CheckState::Passed, "2026-11-28T14:32:10Z"),
        Check {
            job: Some("5".to_owned()),
            ..shard("Spec Runtimes", CheckState::Passed, "2026-11-28T14:32:05Z")
        },
    ]
}

fn summarised() -> Checks {
    let mut checks = Checks::new(heading(), Features::all());
    checks.list(heading(), matrix());
    checks.at(at("2026-11-30T14:33:04Z"));

    checks
}

#[test]
fn a_workflow_under_the_cursor_shows_its_runs_summary_beside_the_list() {
    let mut checks = summarised();
    assert_eq!(checks.wanted(), Some("9".to_owned()));
    assert_eq!(checks.wanted(), None);
    checks.collected(
        "9",
        Ok(vec![
            Artifact {
                name: "brakeman-results".to_owned(),
                size: 9_677,
                digest: Some("sha256:f0e1".to_owned()),
                expired: false,
            },
            Artifact {
                name: "rspec-results-0".to_owned(),
                size: 66_867,
                digest: None,
                expired: true,
            },
        ]),
    );

    insta::assert_snapshot!(screen(&mut checks, 120, 34));
}

#[test]
fn enter_on_a_workflow_steps_into_its_summary_where_a_matrix_unfolds_and_a_job_is_jumped_to() {
    let mut checks = summarised();
    assert_eq!(checks.open(), None);
    assert!(checks.reading());
    let _ = screen(&mut checks, 120, 34);
    assert_eq!(checks.status(), "Continuous Integration · line 7/16");

    for _ in 0..2 {
        checks.run(Action::Next);
    }
    assert_eq!(checks.open(), None);
    let _ = screen(&mut checks, 120, 34);
    assert_eq!(checks.status(), "Continuous Integration · line 9/18");

    for _ in 0..2 {
        checks.run(Action::Previous);
    }
    assert_eq!(checks.open(), Some(Wanted::Log("5".to_owned())));
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Spec Runtimes"));
    assert!(checks.reading());
}

fn lit(checks: &mut Checks, column: u16, row: u16) -> bool {
    let area = Rect::new(0, 0, 120, 34);
    let mut buffer = Buffer::empty(area);
    checks.render(area, &mut buffer);

    buffer[(column, row)].bg == ratatui::style::Color::from(Colors::default().accent)
}

#[test]
fn the_summarys_buttons_are_clicked_not_stopped_on_and_light_up_under_the_pointer() {
    let mut checks = summarised();
    assert_eq!(checks.run_under_cursor(), Some(("9".to_owned(), true)));
    checks.open();
    let _ = screen(&mut checks, 120, 34);
    assert_eq!(checks.status(), "Continuous Integration · line 7/16");
    checks.run(Action::Top);
    assert_eq!(checks.status(), "Continuous Integration · line 7/16");

    assert!(!lit(&mut checks, 50, 11));
    checks.hover(50, 11);
    assert!(lit(&mut checks, 50, 11));
    assert!(!lit(&mut checks, 70, 11));

    assert_eq!(checks.click(50, 11), Some(Wanted::Rerun { run: "9".to_owned(), failed: true }));
    assert_eq!(checks.click(70, 11), Some(Wanted::Rerun { run: "9".to_owned(), failed: false }));
    assert_eq!(checks.click(66, 11), None);
}

#[test]
fn a_forge_that_cannot_run_a_workflow_again_offers_no_buttons() {
    let mut checks = Checks::new(heading(), Features::of([], []));
    checks.list(heading(), matrix());

    assert_eq!(checks.run_under_cursor(), None);
    assert_eq!(checks.wanted(), None);
    assert!(!screen(&mut checks, 120, 34).contains("Re-run"));
}

#[test]
fn an_annotation_in_the_summary_is_one_stop_that_leads_to_its_job_and_an_artifact_copies_its_digest()
 {
    let mut checks = summarised();
    checks.collected(
        "9",
        Ok(vec![Artifact {
            name: "brakeman-results".to_owned(),
            size: 9_677,
            digest: Some("sha256:f0e1".to_owned()),
            expired: false,
        }]),
    );
    checks.open();
    let _ = screen(&mut checks, 120, 34);
    checks.run(Action::Bottom);
    let _ = screen(&mut checks, 120, 34);
    assert_eq!(checks.copied(), Some("sha256:f0e1".to_owned()));

    checks.run(Action::Previous);
    assert_eq!(checks.open(), None);
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Tests (shard 0)"));
}

#[test]
fn enter_on_a_check_asks_for_its_log_once_and_steps_into_it() {
    let mut checks = listed();

    assert_eq!(checks.open(), Some(Wanted::Log("77".to_owned())));
    assert!(checks.reading());
    assert!(screen(&mut checks, 120, 24).contains("Run cargo minimal-versions check"));
    assert!(checks.back());
    assert_eq!(checks.open(), None);
    assert!(checks.back());
    assert!(!checks.back());
}

#[test]
fn a_log_that_arrives_opens_the_failed_step_with_the_cursor_on_its_error() {
    let mut checks = listed();
    checks.open();
    let _ = screen(&mut checks, 120, 30);
    checks.log("77", Ok(LOG.to_owned()));

    insta::assert_snapshot!(screen(&mut checks, 120, 30));
    assert_eq!(checks.copied(), Some("Process completed with exit code 1.".to_owned()));
}

#[test]
fn enter_on_a_step_or_a_group_of_its_log_folds_and_unfolds_it() {
    let mut checks = listed();
    checks.open();
    checks.log("77", Ok(LOG.to_owned()));
    assert!(!screen(&mut checks, 120, 30).contains("       cargo minimal-versions check"));

    for _ in 0..4 {
        checks.run(Action::Previous);
    }
    assert_eq!(checks.copied(), None);
    checks.open();
    assert!(screen(&mut checks, 120, 30).contains("       cargo minimal-versions check"));

    checks.run(Action::Previous);
    checks.open();
    assert!(!screen(&mut checks, 120, 30).contains("Compiling"));
}

#[test]
fn a_log_that_is_refused_says_why_where_the_log_would_be() {
    let mut checks = listed();
    checks.open();
    checks.log("77", Err("GitHub no longer keeps this log".to_owned()));
    let _ = screen(&mut checks, 120, 30);
    for _ in 0..3 {
        checks.run(Action::Next);
    }
    checks.open();

    assert!(screen(&mut checks, 120, 30).contains("GitHub no longer keeps this log"));
}

#[test]
fn a_check_with_no_job_behind_it_shows_its_summary_and_asks_for_no_log() {
    let mut checks = listed();
    checks.run(Action::Bottom);

    assert_eq!(checks.open(), None);
    let drawn = screen(&mut checks, 120, 24);
    assert!(drawn.contains("94.0% (+0.0%) compared to 988f5a4"));
    assert!(drawn.contains("There is no log to read here: o opens it in the browser"));
}

#[test]
fn a_forge_that_keeps_no_logs_is_asked_for_none() {
    let mut checks = Checks::new(heading(), Features::of([], []));
    checks.list(heading(), ran());
    checks.run(Action::Next);

    assert_eq!(checks.open(), None);
    assert!(checks.reading());
}

#[test]
fn a_narrow_terminal_shows_the_list_or_the_check_but_not_both() {
    let mut checks = listed();
    let drawn = screen(&mut checks, 80, 24);
    assert!(drawn.contains("Check Typos"));
    assert!(!drawn.contains("Set up job"));

    checks.open();
    let drawn = screen(&mut checks, 80, 24);
    assert!(!drawn.contains("Check Typos"));
    assert!(drawn.contains("Set up job"));
}

#[test]
fn a_click_folds_a_workflow_and_steps_into_its_summary_or_a_check() {
    let mut checks = listed();
    let _ = screen(&mut checks, 120, 24);

    assert_eq!(checks.click(8, 11), None);
    assert_eq!(checks.click(8, 12), None);
    assert_eq!(checks.copied(), Some("Check Pull Requests".to_owned()));
    assert_eq!(checks.click(8, 11), None);
    assert!(!checks.reading());

    assert_eq!(checks.click(8, 12), None);
    assert!(checks.reading());
    assert_eq!(checks.selected(), None);

    assert_eq!(checks.click(5, 13), Some(Wanted::Log("77".to_owned())));
    assert!(checks.reading());
    assert_eq!(checks.click(5, 8), None);
    assert_eq!(checks.click(5, 23), None);
}

#[test]
fn a_click_on_a_step_folds_it_and_the_wheel_scrolls_whichever_side_it_is_over() {
    let mut checks = listed();
    checks.open();
    checks.log("77", Ok(LOG.to_owned()));
    let _ = screen(&mut checks, 120, 30);

    assert_eq!(checks.click(60, 16), None);
    assert!(!screen(&mut checks, 120, 30).contains("Compiling"));
    assert_eq!(checks.click(60, 16), None);
    assert!(screen(&mut checks, 120, 30).contains("Compiling"));

    checks.wheel(60, 16, true);
    assert_eq!(checks.status(), "Check Minimal Versions · line 12/16");
    checks.wheel(5, 13, true);
    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Check Typos"));
    assert!(checks.reading());
}

#[test]
fn a_narrow_terminal_gives_the_check_a_way_back_to_the_list_that_can_be_clicked() {
    let mut checks = listed();
    checks.open();
    assert!(screen(&mut checks, 80, 24).contains("‹ All checks"));

    assert_eq!(checks.click(4, 8), None);
    assert!(!checks.reading());
    assert!(screen(&mut checks, 80, 24).contains("Check Typos"));
}

#[test]
fn two_runs_of_one_workflow_are_listed_apart_under_the_event_that_started_each() {
    let other = |event: &str, id: &str| {
        let mut check = check(Some("Continuous Integration"), "check-title", CheckState::Passed);
        if let Some(run) = &mut check.run {
            run.id = id.to_owned();
            run.event = event.to_owned();
        }

        check
    };
    let mut checks = Checks::new(heading(), Features::all());
    checks.list(heading(), vec![other("pull_request", "9"), other("pull_request_target", "10")]);

    assert_eq!(checks.copied(), Some("Continuous Integration · pull_request".to_owned()));
    assert_eq!(checks.run_under_cursor(), Some(("9".to_owned(), false)));
    checks.run(Action::Bottom);
    assert_eq!(checks.run_under_cursor(), Some(("10".to_owned(), false)));
}

#[test]
fn a_reload_keeps_the_cursor_on_the_check_it_was_on() {
    let mut checks = listed();
    checks.run(Action::Next);
    let mut again = ran();
    again.reverse();
    checks.list(heading(), again);

    assert_eq!(checks.selected().map(|check| check.name.as_str()), Some("Check Typos"));
}

#[test]
fn a_pull_request_with_no_checks_says_so() {
    let mut checks = Checks::new(heading(), Features::all());

    assert!(checks.is_empty());
    assert_eq!(checks.status(), "no checks");
    assert!(screen(&mut checks, 80, 12).contains("No checks ran on this pull request"));
}

#[test]
fn the_cursor_goes_across_to_the_check_and_back_to_the_list_without_folding_anything() {
    let mut checks = listed();
    assert_eq!(checks.across(), Some(Wanted::Log("77".to_owned())));
    assert!(checks.reading());
    assert_eq!(checks.across(), None);
    assert!(checks.back());

    checks.run(Action::Top);
    assert_eq!(checks.across(), None);
    assert!(!checks.reading());
    checks.run(Action::Next);
    assert_eq!(checks.copied(), Some("Continuous Integration".to_owned()));
    assert_eq!(checks.across(), None);
    assert!(checks.reading());
}
