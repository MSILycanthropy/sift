//! What a key does to the list of pull requests, and the keys it comes with.

use keys::{Keymap, keymap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    Next,
    Previous,
    HalfPageDown,
    HalfPageUp,
    PageDown,
    PageUp,
    Top,
    Bottom,
    NextFilter,
    PreviousFilter,
}

pub const LIST: &str = "List";

pub fn keymap() -> Keymap<Command> {
    use Command as C;

    keymap! {
        "List" {
            "next-pull-request" => C::Next, "Next pull request", ["j", "↓"], hint: "next";
            "previous-pull-request" => C::Previous, "Previous pull request", ["k", "↑"], hint: "previous";
            "list-half-page-down" => C::HalfPageDown, "Down half a page", ["C-d"];
            "list-half-page-up" => C::HalfPageUp, "Up half a page", ["C-u"];
            "list-page-down" => C::PageDown, "Down a page", ["PgDn", "Space"];
            "list-page-up" => C::PageUp, "Up a page", ["PgUp"];
            "first-pull-request" => C::Top, "First pull request", ["gg", "Home"];
            "last-pull-request" => C::Bottom, "Last pull request", ["G", "End"];
            "next-filter" => C::NextFilter, "Next filter", ["Tab"], hint: "filter";
            "previous-filter" => C::PreviousFilter, "Previous filter", ["S-Tab"];
        }
    }
    .expect("the list's own keys are spelt right and do not clash")
}
