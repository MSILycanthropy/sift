//! A label's colour made into a pill that reads on whatever theme it is drawn over.

use std::ops::RangeInclusive;

use hue::Rgb;
use palette::color_difference::Wcag21RelativeContrast;
use palette::{FromColor, Mix, Okhsl, Srgb};

/// How far a pill's ground leans from the theme's background toward its label.
const TINT: f32 = 0.22;

/// The lightness a label is held within before it tints the ground, so a
/// black or a white label still colours its pill.
const TINTING: RangeInclusive<f32> = 0.45..=0.80;

/// How many times the search for a lightness that reads halves its range.
const HALVINGS: usize = 12;

/// A pill's two colours: the ground it is filled with, a tint of the theme's
/// background, and the ink its name is written in, the label's own hue at
/// the lightness nearest its own that still reads on that ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pill {
    pub ground: Rgb,
    pub ink: Rgb,
}

impl Pill {
    pub fn of(label: Rgb, background: Rgb, foreground: Rgb) -> Self {
        let dark = luminance(background) < luminance(foreground);
        let color = Okhsl::from_color(precise(label));
        let lightness = color.lightness.clamp(*TINTING.start(), *TINTING.end());
        let tint = Srgb::from_color(Okhsl { lightness, ..color });
        let ground = displayed(precise(background).mix(tint, TINT));
        let reading = |lightness: f32| {
            let ink = displayed(Srgb::from_color(Okhsl { lightness, ..color }));
            precise(ink).has_min_contrast_text(precise(ground)).then_some(ink)
        };
        if let Some(ink) = reading(color.lightness) {
            return Self { ground, ink };
        }

        let mut failing = color.lightness;
        let mut passing = if dark { 1.0 } else { 0.0 };
        for _ in 0..HALVINGS {
            let between = f32::midpoint(failing, passing);
            if reading(between).is_some() {
                passing = between;
            } else {
                failing = between;
            }
        }

        Self { ground, ink: reading(passing).unwrap_or(foreground) }
    }

    pub fn contrast(&self) -> f32 {
        precise(self.ink).relative_contrast(precise(self.ground))
    }
}

fn precise(color: Rgb) -> Srgb<f32> {
    Srgb::new(color.red, color.green, color.blue).into_format()
}

fn displayed(color: Srgb<f32>) -> Rgb {
    let color: Srgb<u8> = color.into_format();

    Rgb::new(color.red, color.green, color.blue)
}

fn luminance(color: Rgb) -> f32 {
    precise(color).relative_luminance().luma
}
