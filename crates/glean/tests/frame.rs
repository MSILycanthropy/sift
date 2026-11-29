//! That Glean's keys reach its commands, and that its palette offers them.

use std::collections::BTreeMap;

use glean::command::Command;
use glean::frame::{self, Action, HINTED};
use keys::{Key, Pending, Pressed, Rebindings};

fn pressed(keys: &str) -> Pressed<Action> {
    let keymap = frame::keymap().expect("Glean's keys do not clash");
    let mut pending = Pending::default();
    let sequence: keys::Sequence = keys.parse().expect("the test spells its keys right");
    let mut last = Pressed::Nothing;
    for key in sequence.keys() {
        last = keymap.press(&mut pending, *key, &[]);
    }

    last
}

#[test]
fn the_lists_keys_and_gleans_own_live_in_one_keymap() {
    assert_eq!(
        pressed("j"),
        Pressed::Command { command: Action::List(Command::Next), count: None }
    );
    assert_eq!(
        pressed("gg"),
        Pressed::Command { command: Action::List(Command::Top), count: None }
    );
    assert_eq!(pressed("q"), Pressed::Command { command: Action::Quit, count: None });
    assert_eq!(pressed("Esc"), Pressed::Command { command: Action::Quit, count: None });
    assert_eq!(pressed("r"), Pressed::Command { command: Action::Reload, count: None });
    assert_eq!(pressed("F5"), Pressed::Command { command: Action::Reload, count: None });
    assert_eq!(pressed("o"), Pressed::Command { command: Action::Browse, count: None });
}

#[test]
fn every_hinted_command_exists() {
    let keymap = frame::keymap().expect("Glean's keys do not clash");
    let names: Vec<&str> = keymap.names().collect();

    assert!(HINTED.iter().all(|name| names.contains(name)));
}

#[test]
fn the_palette_offers_every_command_but_itself() {
    let keymap = frame::keymap().expect("Glean's keys do not clash");
    let labels: Vec<String> =
        frame::commands(&keymap).into_iter().map(|entry| entry.label).collect();

    assert!(labels.contains(&"Quit".to_owned()));
    assert!(!labels.contains(&"Command palette".to_owned()));
}

#[test]
fn a_rebinding_replaces_the_keys_a_command_came_with() {
    let keymap = frame::keymap().expect("Glean's keys do not clash");
    let keys = keys::Sequence::all(&["x"]).expect("x is a key");
    let rebindings = Rebindings { commands: BTreeMap::from([("quit".to_owned(), keys)]) };
    let rebound = frame::rebound(&keymap, &rebindings).expect("x is free");
    let mut pending = Pending::default();
    let key: Key = "x".parse().expect("x is a key");

    assert_eq!(
        rebound.press(&mut pending, key, &[]),
        Pressed::Command { command: Action::Quit, count: None }
    );
}

#[test]
fn control_comma_opens_the_settings_from_the_list() {
    assert_eq!(pressed("C-,"), Pressed::Command { command: Action::Settings, count: None });
}
