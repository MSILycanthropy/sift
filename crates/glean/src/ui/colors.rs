//! The colours Glean draws with: Sift's tints, and the ones only a forge needs.

use hue::{Ansi, Palette, Rgb, Slot};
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

impl Default for Colors {
    fn default() -> Self {
        Self { tints: Tints::default(), accent: BLUE, merged: PURPLE }
    }
}
