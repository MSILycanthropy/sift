//! An opaque 8-bit-per-channel colour.

use std::fmt;
use std::ops::RangeInclusive;

use palette::color_difference::Wcag21RelativeContrast;
use palette::{FromColor, Okhsl, Srgb};
use ratatui::style::Color;

/// How many times a search for a colour that reads halves its range.
const HALVINGS: usize = 12;

/// How far one colour must stand out from another to be read, as WCAG asks
/// it of body text, or of large text and the marks around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Contrast {
    #[default]
    Text,
    Large,
}

/// A colour, in the only form every frontend agrees on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    const BLACK: Self = Self::new(0, 0, 0);
    const WHITE: Self = Self::new(0xff, 0xff, 0xff);

    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    pub fn is_light(self) -> bool {
        self.contrast(Self::BLACK) > self.contrast(Self::WHITE)
    }

    #[must_use]
    pub const fn blend(self, other: Self, amount: u8) -> Self {
        Self::new(
            mix(self.red, other.red, amount),
            mix(self.green, other.green, amount),
            mix(self.blue, other.blue, amount),
        )
    }

    pub fn contrast(self, other: Self) -> f32 {
        self.precise().relative_contrast(other.precise())
    }

    pub fn reads_on(self, ground: Self, contrast: Contrast) -> bool {
        match contrast {
            Contrast::Text => self.precise().has_min_contrast_text(ground.precise()),
            Contrast::Large => self.precise().has_min_contrast_large_text(ground.precise()),
        }
    }

    #[must_use]
    pub fn legible(self, ground: Self, contrast: Contrast) -> Self {
        if self.reads_on(ground, contrast) {
            return self;
        }
        let color = Okhsl::from_color(self.precise());
        let lit = |lightness: f32| Self::displayed(Srgb::from_color(Okhsl { lightness, ..color }));
        let mut failing = color.lightness;
        let mut passing = if ground.is_light() { 0.0 } else { 1.0 };
        for _ in 0..HALVINGS {
            let between = f32::midpoint(failing, passing);
            if lit(between).reads_on(ground, contrast) {
                passing = between;
            } else {
                failing = between;
            }
        }

        lit(passing)
    }

    #[must_use]
    pub fn faded(self, ground: Self, contrast: Contrast) -> Self {
        if !self.reads_on(ground, contrast) {
            return self;
        }
        let (mut passing, mut failing) = (u8::MIN, u8::MAX);
        while failing - passing > 1 {
            let between = u8::midpoint(passing, failing);
            if self.blend(ground, between).reads_on(ground, contrast) {
                passing = between;
            } else {
                failing = between;
            }
        }

        self.blend(ground, passing)
    }

    #[must_use]
    pub fn lit(self, lightness: RangeInclusive<f32>) -> Self {
        let color = Okhsl::from_color(self.precise());
        let lightness = color.lightness.clamp(*lightness.start(), *lightness.end());

        Self::displayed(Srgb::from_color(Okhsl { lightness, ..color }))
    }

    fn precise(self) -> Srgb<f32> {
        Srgb::new(self.red, self.green, self.blue).into_format()
    }

    fn displayed(color: Srgb<f32>) -> Self {
        let color: Srgb<u8> = color.into_format();

        Self::new(color.red, color.green, color.blue)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }
}

impl From<Rgb> for Color {
    fn from(rgb: Rgb) -> Self {
        Self::Rgb(rgb.red, rgb.green, rgb.blue)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a weighted average of two u8 is a u8")]
const fn mix(base: u8, accent: u8, amount: u8) -> u8 {
    let (base, accent, amount) = (base as u16, accent as u16, amount as u16);
    ((base * (255 - amount) + accent * amount) / 255) as u8
}
