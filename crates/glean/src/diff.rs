//! Glean's own frame around Sift's diff: its keys beside the diff's, and the rows its palette offers.

use std::path::PathBuf;

use keys::{Binding, Keymap, Result, Sequence, keymap};
use picker::Entry;
use sift::command::{self, Command};

/// What a key does while a pull request's diff is on screen: one of the
/// diff's commands, or one of Glean's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Diff(Command),
    Conversation,
    NextTab,
    PreviousTab,
    NextCommit,
    PreviousCommit,
    Reply,
    Resolve,
    Comment,
    Submit,
    Approve,
    Delete,
    Edit,
    Back,
    Palette,
    FindFile,
    GoToLine,
    Browse,
    Settings,
    Keys,
    Quit,
}

/// What choosing a row of the diff's palette does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Action(Action),
    Line(usize),
    File(PathBuf),
}

/// The commands the footer names, most wanted first.
pub const HINTED: [&str; 13] = [
    "next-commit",
    "reply",
    "resolve-thread",
    "next-hunk",
    "next-file",
    "toggle-viewed",
    "comment-on-line",
    "submit-review",
    "toggle-file-list",
    "find-file",
    "toggle-layout",
    "next-tab",
    "back",
];

/// The condition that holds while the cursor is on a thread.
pub const THREAD: &str = "on a thread";

/// The condition that holds while the diff is of one commit alone.
pub const COMMIT: &str = "in a commit";

/// The commands a commit's diff leaves out, since it is only for reading.
pub const WRITING: [&str; 8] = [
    "reply",
    "resolve-thread",
    "edit-comment",
    "delete-comment",
    "comment-on-line",
    "submit-review",
    "approve",
    "toggle-viewed",
];

/// The keys Sift moves between files with that Glean moves between a pull
/// request's tabs with instead.
const TABBING: [&str; 2] = ["Tab", "S-Tab"];

pub fn keymap() -> Result<Keymap<Action>> {
    use Action as A;

    let own = keymap! {
        "General" {
            "next-tab" => A::NextTab, "Next tab", ["Tab"], hint: "tab";
            "previous-tab" => A::PreviousTab, "Previous tab", ["S-Tab"];
            "conversation" => A::Conversation, "Conversation", [];
            "next-commit" => A::NextCommit, "Next commit", ["]g"], hint: "commit", when: COMMIT;
            "previous-commit" => A::PreviousCommit, "Previous commit", ["[g"], when: COMMIT;
            "palette" => A::Palette, "Command palette", [":", "C-t"];
            "back" => A::Back, "Back to the list", ["q", "Esc"], hint: "back", pinned: true;
            "open-in-browser" => A::Browse, "Open in the browser", ["gx"];
            "settings" => A::Settings, "Settings and keys", ["C-,"];
            "keys" => A::Keys, "Keys", [];
            "quit" => A::Quit, "Quit", ["ZZ", "C-c"];
        }
        "Files" {
            "find-file" => A::FindFile, "Find file", ["/", "C-f", "C-p"], hint: "find";
        }
        "Diff" {
            "go-to-line" => A::GoToLine, "Go to a line", ["C-g"];
        }
        "Annotations" {
            "reply" => A::Reply, "Reply to the thread", ["r"], hint: "reply", when: THREAD;
            "resolve-thread" => A::Resolve, "Resolve the thread, or open it again", ["R"], hint: "resolve", when: THREAD;
            "edit-comment" => A::Edit, "Edit your comment", ["e"], when: THREAD;
            "delete-comment" => A::Delete, "Delete your comment", ["D"], when: THREAD;
            "comment-on-line" => A::Comment, "Comment on the line or the selected lines", ["c"], hint: "comment";
            "submit-review" => A::Submit, "Approve or request changes", ["S"], hint: "review";
            "approve" => A::Approve, "Approve", ["A"];
        }
    }?;
    let tabbing = Sequence::all(&TABBING)?;
    let diff = command::keymap().into_iter().map(|binding| Binding {
        keys: binding.keys.iter().filter(|keys| !tabbing.contains(keys)).cloned().collect(),
        ..binding.map(A::Diff)
    });

    Ok(Keymap::new(diff)?.joined(own)?.arranged(&sift::frame::SECTIONS))
}

pub fn commands(keymap: &Keymap<Action>, holding: &[&str]) -> Vec<Entry<Target>> {
    keymap
        .bindings()
        .iter()
        .filter(|binding| binding.command != Action::Palette)
        .filter_map(|binding| Entry::of(binding, holding))
        .map(|entry| entry.map(Target::Action))
        .collect()
}

pub fn files(changed: Vec<PathBuf>, known: &[PathBuf]) -> Vec<Entry<Target>> {
    let unchanged: Vec<PathBuf> =
        known.iter().filter(|path| !changed.contains(path)).cloned().collect();

    changed
        .into_iter()
        .chain(unchanged)
        .map(|path| {
            let label = path.display().to_string();
            Entry::new(Target::File(path), label)
        })
        .collect()
}

pub fn leading(query: &str) -> Vec<Entry<Target>> {
    match query.trim().parse::<usize>() {
        Ok(line) if line > 0 => vec![Entry::new(Target::Line(line), format!("Go to line {line}"))],
        _ => Vec::new(),
    }
}
