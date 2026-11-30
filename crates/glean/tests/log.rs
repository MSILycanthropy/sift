//! That a job's log is cut into its steps and groups, with its marks and colours read.

use glean::log::{self, Entry, Level, Paint};
use glean::model::{CheckState, Step};

const LOG: &str = include_str!("fixtures/job.log");

fn step(number: u32, name: &str, state: CheckState, started: &str) -> Step {
    Step {
        number,
        name: name.to_owned(),
        state,
        started: Some(started.parse().expect("the test spells its time right")),
        completed: None,
    }
}

fn steps() -> Vec<Step> {
    vec![
        step(1, "Set up job", CheckState::Passed, "2026-11-28T14:32:21Z"),
        step(2, "Run actions/checkout@v4", CheckState::Passed, "2026-11-28T14:32:22Z"),
        step(3, "Run cargo minimal-versions check", CheckState::Failed, "2026-11-28T14:32:37Z"),
        step(4, "Post Run rust-cache", CheckState::Skipped, "2026-11-28T14:33:04Z"),
        step(5, "Post Run actions/checkout@v4", CheckState::Passed, "2026-11-28T14:33:04Z"),
    ]
}

fn texts(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Line(line) => line.text(),
            Entry::Group { title, lines } => format!("[{title}: {}]", lines.len()),
        })
        .collect()
}

#[test]
fn each_line_goes_to_the_step_that_had_started_when_it_was_printed() {
    let sections = log::read(LOG, &steps());

    assert_eq!(sections.len(), 5);
    assert_eq!(texts(&sections[0]), ["Current runner version: '2.338.2'", "[Operating System: 1]"]);
    assert_eq!(
        texts(&sections[1]),
        ["[Run actions/checkout@v4: 1]", "Syncing repository: ratatui/ratatui"]
    );
    assert_eq!(sections[2].len(), 5);
    assert_eq!(sections[3], []);
    assert_eq!(
        texts(&sections[4]),
        ["Post job cleanup.", "/usr/bin/git version", "Cleaning up orphan processes"]
    );
}

#[test]
fn a_step_that_began_in_the_second_the_last_one_ended_starts_at_its_group_or_its_cleanup() {
    let sections = log::read(LOG, &steps());

    assert_eq!(texts(&sections[2])[0], "[Run cargo minimal-versions check: 1]");
    assert_eq!(texts(&sections[2])[4], "Process completed with exit code 1.");
    assert_eq!(texts(&sections[4])[0], "Post job cleanup.");
}

#[test]
fn the_runners_marks_become_levels_and_its_own_bookkeeping_is_dropped() {
    let sections = log::read(LOG, &steps());
    let levels: Vec<Level> = sections[2]
        .iter()
        .filter_map(|entry| match entry {
            Entry::Line(line) => Some(line.level),
            Entry::Group { .. } => None,
        })
        .collect();

    assert_eq!(levels, [Level::Plain, Level::Plain, Level::Warning, Level::Error]);
    assert!(sections[2][4].failed());
    assert!(matches!(&sections[4][1], Entry::Line(line) if line.level == Level::Command));
    assert!(
        !sections[1]
            .iter()
            .any(|entry| texts(std::slice::from_ref(entry))[0].contains("end-action"))
    );
}

#[test]
fn colours_are_kept_as_runs_and_every_other_escape_and_the_timestamp_are_dropped() {
    let sections = log::read(LOG, &steps());
    let Entry::Line(compiling) = &sections[2][1] else {
        panic!("the second entry of the failing step is a line");
    };
    let Entry::Line(failed) = &sections[2][2] else {
        panic!("the third entry of the failing step is a line");
    };

    assert_eq!(compiling.text(), "   Compiling ratatui v0.30.0");
    assert_eq!((compiling.runs[0].paint, compiling.runs[0].bold), (Some(Paint::Indexed(2)), true));
    assert_eq!((compiling.runs[1].paint, compiling.runs[1].bold), (None, false));
    assert_eq!(failed.runs[0].paint, Some(Paint::Indexed(9)));
    assert_eq!(failed.text(), "error[E0425]: cannot find value `fd`    in this scope");
}

#[test]
fn a_log_with_no_steps_to_cut_it_by_is_one_section() {
    let sections = log::read(LOG, &[]);

    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].len(), 12);
}
