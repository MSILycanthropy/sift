//! That Glean asks the terminal for the colours it needs beyond Sift's, and falls back whole.

use glean::ui::Colors;
use hue::{Ansi, Palette, Rgb, Slot};

fn replies(colors: &[(&str, &str)]) -> Palette {
    let replies: Vec<String> =
        colors.iter().map(|(slot, color)| format!("\u{1b}]{slot};rgb:{color}\u{7}")).collect();
    let replies = replies.concat();

    Palette::from_replies(replies.as_bytes())
}

const SIFTS: [(&str, &str); 5] = [
    ("11", "ffff/ffff/ffff"),
    ("10", "0000/0000/0000"),
    ("4;1", "cc00/0000/0000"),
    ("4;2", "0000/8800/0000"),
    ("4;3", "aa00/8800/0000"),
];

#[test]
fn blue_and_magenta_are_asked_for_beside_the_colours_sift_asks_for() {
    assert!(Colors::slots().contains(&Slot::Ansi(Ansi::Blue)));
    assert!(Colors::slots().contains(&Slot::Ansi(Ansi::Magenta)));
    assert!(Colors::slots().contains(&Slot::Background));
}

#[test]
fn the_accent_and_merged_take_the_terminals_own_blue_and_magenta() {
    let mut answered = SIFTS.to_vec();
    answered.extend([("4;4", "0000/5555/ffff"), ("4;5", "8888/0000/cccc")]);
    let colors = Colors::from_palette(&replies(&answered));

    assert_eq!(colors.accent, Rgb::new(0x00, 0x55, 0xff));
    assert_eq!(colors.merged, Rgb::new(0x88, 0x00, 0xcc));
    assert_eq!(colors.tints.background, Rgb::new(0xff, 0xff, 0xff));
}

#[test]
fn a_terminal_that_leaves_one_unanswered_gets_the_bundled_colours_whole() {
    assert_eq!(Colors::from_palette(&replies(&SIFTS)), Colors::default());
}
