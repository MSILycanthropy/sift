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
    assert_eq!(pressed("Tab"), command(Action::Files));
    assert_eq!(pressed("S-Tab"), command(Action::Files));
    assert_eq!(pressed("f"), command(Action::Files));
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
        page::commands(&keymap).into_iter().map(|entry| entry.label).collect();

    assert!(labels.contains(&"Files changed".to_owned()));
    assert!(!labels.contains(&"Command palette".to_owned()));
}
