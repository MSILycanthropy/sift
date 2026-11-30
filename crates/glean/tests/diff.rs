//! That the diff's keys and Glean's own sit in one keymap, and that its palette offers them.

use std::path::PathBuf;

use glean::diff::{self, Action, HINTED, Target};
use keys::{Pending, Pressed, Sequence};
use sift::command::Command;

fn pressed(keys: &str, holding: &[&str]) -> Pressed<Action> {
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let mut pending = Pending::default();
    let sequence: Sequence = keys.parse().expect("the test spells its keys right");
    let mut last = Pressed::Nothing;
    for key in sequence.keys() {
        last = keymap.press(&mut pending, *key, holding);
    }

    last
}

fn command(action: Action) -> Pressed<Action> {
    Pressed::Command { command: action, count: None }
}

#[test]
fn sifts_keys_and_gleans_own_live_in_one_keymap() {
    assert_eq!(pressed("n", &[]), command(Action::Diff(Command::NextHunk)));
    assert_eq!(pressed("]f", &[]), command(Action::Diff(Command::NextFile)));
    assert_eq!(pressed("[f", &[]), command(Action::Diff(Command::PreviousFile)));
    assert_eq!(pressed("q", &[]), command(Action::Back));
    assert_eq!(pressed("gx", &[]), command(Action::Browse));
    assert_eq!(pressed("ZZ", &[]), command(Action::Quit));
}

#[test]
fn tab_and_shift_tab_leave_sifts_files_for_the_pull_requests_tabs() {
    assert_eq!(pressed("Tab", &[]), command(Action::NextTab));
    assert_eq!(pressed("S-Tab", &[]), command(Action::PreviousTab));
}

#[test]
fn o_unfolds_in_the_diff_as_it_does_in_sift() {
    assert_eq!(pressed("o", &[]), command(Action::Diff(Command::ExpandFold)));
}

#[test]
fn escape_goes_back_only_once_nothing_is_selected() {
    assert_eq!(pressed("Esc", &[]), command(Action::Back));
    assert_eq!(
        pressed("Esc", &[sift::ui::SELECTING]),
        command(Action::Diff(Command::ClearSelection))
    );
}

#[test]
fn the_keys_that_step_between_threads_are_sifts_own() {
    assert_eq!(pressed("]d", &[]), command(Action::Diff(Command::NextAnnotation)));
    assert_eq!(pressed("[d", &[]), command(Action::Diff(Command::PreviousAnnotation)));
}

#[test]
fn every_hinted_command_exists() {
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let names: Vec<&str> = keymap.names().collect();

    assert!(HINTED.iter().all(|name| names.contains(name)));
}

#[test]
fn the_palette_offers_every_command_but_itself() {
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    let labels: Vec<String> =
        diff::commands(&keymap, &[]).into_iter().map(|entry| entry.label).collect();

    assert!(labels.contains(&"Back to the list".to_owned()));
    assert!(labels.contains(&"Next hunk".to_owned()));
    assert!(!labels.contains(&"Command palette".to_owned()));
}

#[test]
fn changed_files_are_offered_before_the_ones_that_did_not_change() {
    let known = [PathBuf::from("a.rs"), PathBuf::from("b.rs"), PathBuf::from("c.rs")];
    let offered: Vec<String> = diff::files(vec![PathBuf::from("c.rs")], &known)
        .into_iter()
        .map(|entry| entry.label)
        .collect();

    assert_eq!(offered, ["c.rs", "a.rs", "b.rs"]);
}

#[test]
fn a_number_typed_into_the_palette_offers_to_go_to_that_line() {
    let offered: Vec<Target> =
        diff::leading(" 42 ").into_iter().map(|entry| entry.target).collect();

    assert_eq!(offered, [Target::Line(42)]);
    assert_eq!(diff::leading("0"), Vec::new());
    assert_eq!(diff::leading("next"), Vec::new());
}

#[test]
fn control_comma_opens_the_settings_from_the_diff() {
    assert_eq!(pressed("C-,", &[]), command(Action::Settings));
}

#[test]
fn in_a_commit_the_bracket_g_keys_step_between_commits_and_elsewhere_do_not() {
    assert_eq!(pressed("]g", &[diff::COMMIT]), command(Action::NextCommit));
    assert_eq!(pressed("[g", &[diff::COMMIT]), command(Action::PreviousCommit));
    assert_ne!(pressed("]g", &[]), command(Action::NextCommit));
}

#[test]
fn every_command_a_commits_diff_leaves_out_exists() {
    let keymap = diff::keymap().expect("the diff's keys do not clash");
    for name in diff::WRITING {
        assert!(keymap.names().any(|known| known == name), "{name}");
    }
}
