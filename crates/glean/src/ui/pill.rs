//! A label's colour made into a pill that reads on whatever theme it is drawn over.

use std::ops::RangeInclusive;

use hue::{Contrast, Rgb};

/// How far a pill's ground leans from the theme's background toward its
/// label, out of 255.
const TINT: u8 = 0x38;

/// The lightness a label is held within before it tints the ground, so a
/// black or a white label still colours its pill.
const TINTING: RangeInclusive<f32> = 0.45..=0.80;

/// A pill's two colours: the ground it is filled with, a tint of the theme's
/// background, and the ink its name is written in, the label's own hue at
/// the lightness nearest its own that still reads on that ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pill {
    pub ground: Rgb,
    pub ink: Rgb,
}

impl Pill {
    pub fn of(label: Rgb, background: Rgb) -> Self {
        let ground = background.blend(label.lit(TINTING), TINT);

        Self { ground, ink: label.legible(ground, Contrast::Text) }
    }

    pub fn contrast(&self) -> f32 {
        self.ink.contrast(self.ground)
    }
}
