//! That a label of any colour makes a pill that reads, on a dark theme and a light one, in its own hue.

use std::fmt::Write;

use glean::ui::Pill;
use hue::Rgb;

const NIGHT: (Rgb, Rgb) = (Rgb::new(0x1a, 0x1b, 0x26), Rgb::new(0xc0, 0xca, 0xf5));
const DAY: (Rgb, Rgb) = (Rgb::new(0xff, 0xff, 0xff), Rgb::new(0x1f, 0x23, 0x28));

const LABELS: [(&str, Rgb); 8] = [
    ("bug", Rgb::new(0xd7, 0x3a, 0x4a)),
    ("enhancement", Rgb::new(0xa2, 0xee, 0xef)),
    ("good first issue", Rgb::new(0x70, 0x57, 0xff)),
    ("help wanted", Rgb::new(0x00, 0x86, 0x72)),
    ("question", Rgb::new(0xfb, 0xca, 0x04)),
    ("blue", Rgb::new(0x1d, 0x76, 0xdb)),
    ("black", Rgb::new(0x00, 0x00, 0x00)),
    ("white", Rgb::new(0xff, 0xff, 0xff)),
];

fn table((background, foreground): (Rgb, Rgb)) -> String {
    let mut table = String::new();
    for (name, color) in LABELS {
        let pill = Pill::of(color, background, foreground);
        writeln!(
            table,
            "{name:<17} {color}  ground {}  ink {}  {:>5.2}:1",
            pill.ground,
            pill.ink,
            pill.contrast()
        )
        .expect("writing to a String cannot fail");
    }

    table
}

#[test]
fn every_label_reads_on_a_dark_theme() {
    insta::assert_snapshot!(table(NIGHT));
}

#[test]
fn every_label_reads_on_a_light_theme() {
    insta::assert_snapshot!(table(DAY));
}

#[test]
fn no_pill_falls_short_of_the_contrast_text_needs() {
    for theme in [NIGHT, DAY] {
        for (name, color) in LABELS {
            let contrast = Pill::of(color, theme.0, theme.1).contrast();
            assert!(contrast >= 4.5, "{name} reads at only {contrast:.2}:1");
        }
    }
}

#[test]
fn a_label_that_already_reads_keeps_its_own_colour_as_ink() {
    let enhancement = Rgb::new(0xa2, 0xee, 0xef);

    assert_eq!(Pill::of(enhancement, NIGHT.0, NIGHT.1).ink, enhancement);
}

#[test]
fn a_label_too_dark_to_read_is_lightened_in_its_own_hue() {
    let bug = Pill::of(Rgb::new(0xd7, 0x3a, 0x4a), NIGHT.0, NIGHT.1).ink;
    let blue = Pill::of(Rgb::new(0x1d, 0x76, 0xdb), NIGHT.0, NIGHT.1).ink;

    assert!(bug.red > bug.blue && bug.red > bug.green, "{bug}");
    assert!(blue.blue > blue.red, "{blue}");
}
