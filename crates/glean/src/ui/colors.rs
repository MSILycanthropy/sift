//! The colours Glean draws with: Sift's tints, and the ones only a forge needs.

use std::hash::{DefaultHasher, Hash, Hasher};

use hue::{Ansi, Contrast, Palette, Rgb, Slot};
use ratatui::style::{Color, Modifier, Style};
use sift::theme::{TerminalColors, Tints};

const BLUE: Rgb = Rgb::new(0x7a, 0xa2, 0xf7);
const PURPLE: Rgb = Rgb::new(0xbb, 0x9a, 0xf7);

/// Sift's tints, and beside them the accent Glean picks things out in and the
/// colour of a merged pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Colors {
    pub tints: Tints,
    pub accent: Rgb,
    pub merged: Rgb,
}

impl Colors {
    pub fn slots() -> Vec<Slot> {
        let mut slots = TerminalColors::SLOTS.to_vec();
        slots.extend([Slot::Ansi(Ansi::Blue), Slot::Ansi(Ansi::Magenta)]);

        slots
    }

    pub fn from_palette(palette: &Palette) -> Self {
        let asked = (
            TerminalColors::from_palette(palette),
            palette.ansi(Ansi::Blue),
            palette.ansi(Ansi::Magenta),
        );
        match asked {
            (Some(colors), Some(accent), Some(merged)) => {
                Self { tints: colors.tints(), accent, merged }
            }
            _ => Self::default(),
        }
    }
}

impl Colors {
    pub fn tabs(&self) -> tabs::Styles {
        let accent = Color::from(self.accent);

        tabs::Styles {
            chosen: Style::new()
                .fg(Color::from(self.tints.foreground))
                .add_modifier(Modifier::BOLD),
            edge: Style::new().fg(accent),
            idle: Style::new().fg(Color::from(self.tints.muted)),
            count: Style::new().fg(Color::from(self.tints.gutter)),
            rule: Style::new().fg(Color::from(self.tints.gutter)),
        }
    }
}

/// The hues people are told apart by, each made to read on the page before
/// it is used.
const PEOPLE: [Rgb; 8] = [
    Rgb::new(0x7a, 0xa2, 0xf7),
    Rgb::new(0xbb, 0x9a, 0xf7),
    Rgb::new(0x7d, 0xcf, 0xff),
    Rgb::new(0x9e, 0xce, 0x6a),
    Rgb::new(0xe0, 0xaf, 0x68),
    Rgb::new(0xf7, 0x76, 0x8e),
    Rgb::new(0x73, 0xda, 0xca),
    Rgb::new(0xff, 0x9e, 0x64),
];

impl Colors {
    pub fn person(&self, login: &str) -> Rgb {
        let mut hasher = DefaultHasher::new();
        login.hash(&mut hasher);
        let hue = PEOPLE[usize::try_from(hasher.finish() % 8).unwrap_or(0)];

        hue.legible(self.tints.background, Contrast::Text)
    }
}

impl Default for Colors {
    fn default() -> Self {
        Self { tints: Tints::default(), accent: BLUE, merged: PURPLE }
    }
}
