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
    Comment,
    Reply,
    Resolve,
    Submit,
    Approve,
    Delete,
    Edit,
    Merge,
    Bypass,
    Draft,
    Close,
    Files,
    Commits,
    Checks,
    NextTab,
    PreviousTab,
    Open,
    Copy,
    Rerun,
    Collapse,
    Aside,
    Across,
    Browse,
    Reload,
    Palette,
    Settings,
    Keys,
    Back,
    Quit,
}

/// The condition that holds while the cursor is on a thread.
pub const THREAD: &str = "on a thread";

/// The condition that holds while the list of commits is showing.
pub const COMMITS: &str = "on the commits";

/// The condition that holds while the checks are showing.
pub const CHECKS: &str = "on the checks";

/// The sections the page's keys are listed under, in order.
pub const SECTIONS: [&str; 2] = ["General", "Conversation"];

/// The commands the footer names, most wanted first.
pub const HINTED: [&str; 12] = [
    "reply",
    "resolve-thread",
    "submit-review",
    "next-entry",
    "fold-entry",
    "comment",
    "next-tab",
    "files-changed",
    "resolved-threads",
    "open-in-browser",
    "reload",
    "back",
];

/// The commands the footer names while the list of commits is showing.
pub const LISTED: [&str; 8] = [
    "open-commit",
    "copy-commit",
    "next-entry",
    "next-tab",
    "files-changed",
    "open-in-browser",
    "reload",
    "back",
];

/// The commands the footer names while the checks are showing.
pub const CHECKED: [&str; 10] = [
    "open-check",
    "rerun",
    "fold-workflow",
    "to-the-list",
    "copy-line",
    "next-entry",
    "next-tab",
    "open-in-browser",
    "reload",
    "back",
];

pub fn keymap() -> Result<Keymap<Action>> {
    use Action as A;

    Ok(keymap! {
        "General" {
            "next-tab" => A::NextTab, "Next tab", ["Tab"], hint: "tab";
            "previous-tab" => A::PreviousTab, "Previous tab", ["S-Tab"];
            "files-changed" => A::Files, "Files changed", ["f"], hint: "files";
            "commits" => A::Commits, "Commits", [];
            "checks" => A::Checks, "Checks", [];
            "palette" => A::Palette, "Command palette", [":", "C-t"];
            "reload" => A::Reload, "Reload from GitHub", ["r", "F5"], hint: "reload";
            "open-in-browser" => A::Browse, "Open in the browser", ["o", "gx"], hint: "browser";
            "settings" => A::Settings, "Settings and keys", ["C-,"];
            "keys" => A::Keys, "Keys", [];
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
            "open-commit" => A::Open, "Open the commit's diff", ["Enter"], hint: "open", when: COMMITS;
            "copy-commit" => A::Copy, "Copy the commit's id", ["y"], hint: "copy", when: COMMITS;
            "open-check" => A::Open, "Open the summary or the check, or what is under the cursor", ["Enter"], hint: "open", when: CHECKS;
            "copy-line" => A::Copy, "Copy the line", ["y"], hint: "copy", when: CHECKS;
            "rerun" => A::Rerun, "Run the workflow's jobs again", ["R"], hint: "re-run", when: CHECKS;
            "to-the-list" => A::Aside, "Back to the list of checks", ["h", "←"], hint: "list", when: CHECKS;
            "to-the-check" => A::Across, "Across to the summary or the check", ["l", "→"], when: CHECKS;
            "fold-workflow" => A::Collapse, "Fold or unfold the workflow", ["Space", "za"], hint: "fold", when: CHECKS;
            "resolved-threads" => A::Resolved, "Show or hide resolved threads", ["u"], hint: "resolved";
            "comment" => A::Comment, "Comment on the pull request", ["c"], hint: "comment";
            "reply" => A::Reply, "Reply to the thread", ["r"], hint: "reply", when: THREAD;
            "resolve-thread" => A::Resolve, "Resolve the thread, or open it again", ["R"], hint: "resolve", when: THREAD;
            "edit-comment" => A::Edit, "Edit your comment", ["e"];
            "delete-comment" => A::Delete, "Delete your comment", ["D"];
            "submit-review" => A::Submit, "Approve or request changes", ["S"], hint: "review";
            "approve" => A::Approve, "Approve", ["A"];
            "merge" => A::Merge, "Merge, or change where the pull request stands", ["M"], hint: "merge";
            "bypass-rules" => A::Bypass, "Merge without waiting for requirements, or wait again", ["b"];
            "convert-to-draft" => A::Draft, "Convert to a draft", [];
            "close" => A::Close, "Close the pull request", [];
        }
    }?
    .arranged(&SECTIONS))
}

pub fn key(keymap: &Keymap<Action>, name: &str) -> String {
    let binding = keymap.bindings().iter().find(|binding| binding.name == name);

    binding.and_then(|binding| binding.keys.first()).map(ToString::to_string).unwrap_or_default()
}

pub fn commands(keymap: &Keymap<Action>, holding: &[&str]) -> Vec<Entry<Action>> {
    keymap
        .bindings()
        .iter()
        .filter(|binding| binding.command != Action::Palette)
        .filter_map(|binding| Entry::of(binding, holding))
        .collect()
}
