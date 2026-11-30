//! That the page's keys reach its commands, and that its palette offers them.

use glean::page::{self, Action, HINTED};
use keys::{Pending, Pressed, Sequence};

fn pressed(keys: &str) -> Pressed<Action> {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let mut pending = Pending::default();
    let sequence: Sequence = keys.parse().expect("the test spells its keys right");
    let mut last = Pressed::Nothing;
    for key in sequence.keys() {
        last = keymap.press(&mut pending, *key, &[]);
    }

    last
}

fn command(action: Action) -> Pressed<Action> {
    Pressed::Command { command: action, count: None }
}

#[test]
fn the_pages_keys_walk_the_timeline_and_lead_on_to_the_files() {
    assert_eq!(pressed("j"), command(Action::Next));
    assert_eq!(pressed("Enter"), command(Action::Fold));
    assert_eq!(pressed("u"), command(Action::Resolved));
    assert_eq!(pressed("Tab"), command(Action::NextTab));
    assert_eq!(pressed("S-Tab"), command(Action::PreviousTab));
    assert_eq!(pressed("f"), command(Action::Files));
}

#[test]
fn c_asks_to_comment_on_the_pull_request() {
    assert_eq!(pressed("c"), command(Action::Comment));
}

#[test]
fn q_and_escape_go_back_to_the_list() {
    assert_eq!(pressed("q"), command(Action::Back));
    assert_eq!(pressed("Esc"), command(Action::Back));
    assert_eq!(pressed("ZZ"), command(Action::Quit));
}

#[test]
fn every_hinted_command_exists() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let names: Vec<&str> = keymap.names().collect();

    assert!(HINTED.iter().all(|name| names.contains(name)));
}

#[test]
fn the_palette_offers_every_command_but_itself() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let labels: Vec<String> =
        page::commands(&keymap, &[]).into_iter().map(|entry| entry.label).collect();

    assert!(labels.contains(&"Files changed".to_owned()));
    assert!(!labels.contains(&"Command palette".to_owned()));
    assert!(!labels.contains(&"Reply to the thread".to_owned()));
}

#[test]
fn on_a_thread_r_replies_and_shift_r_resolves_and_elsewhere_r_reloads() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let key = keys.parse().expect("the test spells its keys right");
        keymap.press(&mut Pending::default(), key, holding)
    };

    assert_eq!(press("r", &[page::THREAD]), command(Action::Reply));
    assert_eq!(press("R", &[page::THREAD]), command(Action::Resolve));
    assert_eq!(press("r", &[]), command(Action::Reload));
    assert_eq!(press("R", &[]), Pressed::Nothing);
    assert_eq!(press("F5", &[page::THREAD]), command(Action::Reload));
}

#[test]
fn shift_s_submits_the_review_and_shift_d_deletes_anywhere_on_the_page() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let key = keys.parse().expect("the test spells its keys right");
        keymap.press(&mut Pending::default(), key, holding)
    };

    assert_eq!(press("S", &[]), command(Action::Submit));
    assert_eq!(press("A", &[]), command(Action::Approve));
    assert_eq!(press("M", &[]), command(Action::Merge));
    assert_eq!(page::key(&keymap, "close"), "");
    assert_eq!(page::key(&keymap, "resolve-thread"), "R");
    assert_eq!(press("D", &[page::THREAD]), command(Action::Delete));
    assert_eq!(press("D", &[]), command(Action::Delete));
}

#[test]
fn control_comma_opens_the_settings_from_a_pull_requests_page() {
    assert_eq!(pressed("C-,"), command(Action::Settings));
}

#[test]
fn on_the_commits_enter_opens_one_and_y_copies_its_id() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let sequence: Sequence = keys.parse().expect("the test spells its keys right");
        let mut pending = Pending::default();
        let mut last = Pressed::Nothing;
        for key in sequence.keys() {
            last = keymap.press(&mut pending, *key, holding);
        }

        last
    };

    assert_eq!(press("Enter", &[page::COMMITS]), command(Action::Open));
    assert_eq!(press("y", &[page::COMMITS]), command(Action::Copy));
    assert_eq!(press("Enter", &[]), command(Action::Fold));
    assert_eq!(press("y", &[]), Pressed::Nothing);
}

#[test]
fn every_command_the_commits_footer_names_exists() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    for name in page::LISTED {
        assert!(keymap.names().any(|known| known == name), "{name}");
    }
}

#[test]
fn on_the_checks_enter_opens_one_and_y_copies_a_line_of_its_log() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let key = keys.parse().expect("the test spells its keys right");
        keymap.press(&mut Pending::default(), key, holding)
    };

    assert_eq!(press("Enter", &[page::CHECKS]), command(Action::Open));
    assert_eq!(press("y", &[page::CHECKS]), command(Action::Copy));
    assert_eq!(page::key(&keymap, "checks"), "");
}

#[test]
fn every_command_the_checks_footer_names_exists() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    for name in page::CHECKED {
        assert!(keymap.names().any(|known| known == name), "{name}");
    }
}

#[test]
fn on_the_checks_shift_r_runs_a_workflow_again_and_space_folds_it() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let key = keys.parse().expect("the test spells its keys right");
        keymap.press(&mut Pending::default(), key, holding)
    };

    assert_eq!(press("R", &[page::CHECKS]), command(Action::Rerun));
    assert_eq!(press("Space", &[page::CHECKS]), command(Action::Collapse));
    assert_eq!(press("Space", &[]), command(Action::PageDown));
    assert_eq!(press("R", &[page::THREAD]), command(Action::Resolve));
}

#[test]
fn on_the_checks_h_and_l_go_between_the_list_and_what_is_beside_it() {
    let keymap = page::keymap().expect("the page's keys do not clash");
    let press = |keys: &str, holding: &[&str]| {
        let key = keys.parse().expect("the test spells its keys right");
        keymap.press(&mut Pending::default(), key, holding)
    };

    assert_eq!(press("h", &[page::CHECKS]), command(Action::Aside));
    assert_eq!(press("←", &[page::CHECKS]), command(Action::Aside));
    assert_eq!(press("l", &[page::CHECKS]), command(Action::Across));
    assert_eq!(press("h", &[]), Pressed::Nothing);
}

#[test]
fn e_edits_and_shift_d_deletes_whatever_of_the_viewers_is_under_the_cursor() {
    assert_eq!(pressed("e"), command(Action::Edit));
    assert_eq!(pressed("D"), command(Action::Delete));
}
