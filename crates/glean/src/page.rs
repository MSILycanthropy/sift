//! Glean's frame around one pull request's page: what its keys do, and the rows its palette offers.

use keys::{Keymap, Result, keymap};
use picker::Entry;

/// What a key does on a pull request's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Next,
    Previous,
    HalfPageDown,
    HalfPageUp,
    PageDown,
    PageUp,
    Top,
    Bottom,
    Fold,
    Resolved,
    Files,
    Browse,
    Reload,
    Palette,
    Back,
    Quit,
}

/// The sections the page's keys are listed under, in order.
pub const SECTIONS: [&str; 2] = ["General", "Conversation"];

/// The commands the footer names, most wanted first.
pub const HINTED: [&str; 7] = [
    "next-entry",
    "fold-entry",
    "files-changed",
    "resolved-threads",
    "open-in-browser",
    "reload",
    "back",
];

pub fn keymap() -> Result<Keymap<Action>> {
    use Action as A;

    Ok(keymap! {
        "General" {
            "files-changed" => A::Files, "Files changed", ["Tab", "S-Tab", "f"], hint: "files";
            "palette" => A::Palette, "Command palette", [":", "C-t"];
            "reload" => A::Reload, "Reload from GitHub", ["r", "F5"], hint: "reload";
            "open-in-browser" => A::Browse, "Open in the browser", ["o", "gx"], hint: "browser";
            "back" => A::Back, "Back to the list", ["q", "Esc"], hint: "back", pinned: true;
            "quit" => A::Quit, "Quit", ["ZZ", "C-c"];
        }
        "Conversation" {
            "next-entry" => A::Next, "Next entry", ["j", "↓"], hint: "next";
            "previous-entry" => A::Previous, "Previous entry", ["k", "↑"];
            "scroll-half-page-down" => A::HalfPageDown, "Down half a page", ["C-d"];
            "scroll-half-page-up" => A::HalfPageUp, "Up half a page", ["C-u"];
            "scroll-page-down" => A::PageDown, "Down a page", ["PgDn", "Space"];
            "scroll-page-up" => A::PageUp, "Up a page", ["PgUp"];
            "first-entry" => A::Top, "First entry", ["gg", "Home"];
            "last-entry" => A::Bottom, "Last entry", ["G", "End"];
            "fold-entry" => A::Fold, "Fold or unfold", ["Enter"], hint: "fold";
            "resolved-threads" => A::Resolved, "Show or hide resolved threads", ["u"], hint: "resolved";
        }
    }?
    .arranged(&SECTIONS))
}

pub fn commands(keymap: &Keymap<Action>) -> Vec<Entry<Action>> {
    keymap
        .bindings()
        .iter()
        .filter(|binding| binding.command != Action::Palette)
        .filter_map(|binding| Entry::of(binding, &[]))
        .collect()
}
