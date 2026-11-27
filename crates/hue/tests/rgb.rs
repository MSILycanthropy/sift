//! That a colour can be told light from dark, and moved until it reads on another.

use hue::{Contrast, Rgb};

const NIGHT: Rgb = Rgb::new(0x1a, 0x1b, 0x26);
const PAPER: Rgb = Rgb::new(0xfd, 0xf6, 0xe3);
const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(0xff, 0xff, 0xff);
const RED: Rgb = Rgb::new(0xd7, 0x3a, 0x4a);

#[test]
fn a_colour_is_light_when_black_stands_out_on_it_more_than_white() {
    assert!(PAPER.is_light());
    assert!(WHITE.is_light());
    assert!(!NIGHT.is_light());
    assert!(!BLACK.is_light());
}

#[test]
fn black_on_white_is_the_most_two_colours_can_contrast() {
    assert!((BLACK.contrast(WHITE) - 21.0).abs() < 0.01);
    assert!((RED.contrast(RED) - 1.0).abs() < 0.01);
}

#[test]
fn large_text_reads_with_less_contrast_than_body_text_needs() {
    let grey = Rgb::new(0x8a, 0x8a, 0x8a);

    assert!(grey.reads_on(WHITE, Contrast::Large));
    assert!(!grey.reads_on(WHITE, Contrast::Text));
}

#[test]
fn a_colour_that_already_reads_is_left_as_it_is() {
    assert_eq!(WHITE.legible(NIGHT, Contrast::Text), WHITE);
}

#[test]
fn a_colour_too_close_to_its_ground_is_lightened_on_a_dark_one_and_darkened_on_a_light_one() {
    let on_night = RED.legible(NIGHT, Contrast::Text);
    let on_paper = RED.legible(PAPER, Contrast::Text);

    assert!(
        on_night.reads_on(NIGHT, Contrast::Text) && on_night.contrast(BLACK) > RED.contrast(BLACK)
    );
    assert!(
        on_paper.reads_on(PAPER, Contrast::Text) && on_paper.contrast(WHITE) > RED.contrast(WHITE)
    );
    assert!(on_night.red > on_night.green && on_night.red > on_night.blue, "{on_night}");
}

#[test]
fn a_ground_with_no_hue_of_its_own_is_made_legible_as_a_grey() {
    let grey = BLACK.legible(NIGHT, Contrast::Text);

    assert!(grey.reads_on(NIGHT, Contrast::Text));
    assert_eq!((grey.red, grey.green), (grey.green, grey.blue));
}

#[test]
fn fading_stops_at_the_last_step_that_still_reads() {
    let faded = WHITE.faded(NIGHT, Contrast::Large);

    assert!(faded.reads_on(NIGHT, Contrast::Large));
    assert!(faded.contrast(NIGHT) < 3.2, "{}", faded.contrast(NIGHT));
}

#[test]
fn a_colour_that_does_not_read_to_begin_with_is_not_faded_further() {
    let dim = Rgb::new(0x30, 0x30, 0x3a);

    assert_eq!(dim.faded(NIGHT, Contrast::Large), dim);
}

#[test]
fn black_and_white_are_brought_within_a_band_of_lightness_and_others_left_alone() {
    let band = 0.45..=0.80;

    assert_ne!(BLACK.lit(band.clone()), BLACK);
    assert_ne!(WHITE.lit(band.clone()), WHITE);
    assert!(BLACK.lit(band.clone()).contrast(BLACK) < WHITE.lit(band).contrast(BLACK));
}
