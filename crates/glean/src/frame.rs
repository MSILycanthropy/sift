//! Glean's own frame around its screens: its keys beside the list's, and the rows its palette offers.

use keys::{Keymap, Rebindings, Result, keymap};
use picker::Entry;

use crate::command::{self, Command, LIST};

/// What a key does in Glean: one of the list's commands, or one of Glean's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    List(Command),
    Open,
    Palette,
    Reload,
    Browse,
    Settings,
    Keys,
    Quit,
}

/// The sections Glean's keys are listed under, in order.
pub const SECTIONS: [&str; 2] = ["General", LIST];

/// The commands the footer names, most wanted first.
pub const HINTED: [&str; 8] = [
    "next-pull-request",
    "previous-pull-request",
    "open",
    "next-filter",
    "open-in-browser",
    "reload",
    "palette",
    "quit",
];

pub fn keymap() -> Result<Keymap<Action>> {
    use Action as A;

    let own = keymap! {
        "General" {
            "open" => A::Open, "Open the diff", ["Enter"], hint: "open";
            "palette" => A::Palette, "Command palette", [":", "C-t"], hint: "commands";
            "reload" => A::Reload, "Reload from GitHub", ["r", "F5"], hint: "reload";
            "open-in-browser" => A::Browse, "Open in the browser", ["o", "gx"], hint: "browser";
            "settings" => A::Settings, "Settings and keys", ["C-,"];
            "keys" => A::Keys, "Keys", [];
            "quit" => A::Quit, "Quit", ["q", "ZZ", "C-c"], hint: "quit", pinned: true;
            "back" => A::Quit, "Quit, once nothing is open", ["Esc"];
        }
    }?;

    Ok(command::keymap().map(A::List).joined(own)?.arranged(&SECTIONS))
}

pub fn rebound(keymap: &Keymap<Action>, keys: &Rebindings) -> Result<Keymap<Action>> {
    keymap.clone().rebound(keys)
}

pub fn commands(keymap: &Keymap<Action>) -> Vec<Entry<Action>> {
    keymap
        .bindings()
        .iter()
        .filter(|binding| binding.command != Action::Palette)
        .filter_map(|binding| Entry::of(binding, &[]))
        .collect()
}
