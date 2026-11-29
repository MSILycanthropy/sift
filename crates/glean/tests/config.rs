//! That Glean's settings file holds its own settings, Sift's under `[diff]`, and every key.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use config::Settings;
use glean::config::{Config, Labels, Listing, sections};
use keys::Sequence;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use settings::{Page, Styles, Values};
use sift::command;
use sift::ui::Mode;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

#[test]
fn the_file_holds_gleans_settings_sifts_under_diff_and_every_key() {
    let config: Config = Settings::read::<Config>(&fixture("glean.toml"))
        .expect("the fixture reads")
        .parse()
        .expect("every key is known");

    assert_eq!((config.filter, config.refresh), (Some(Listing::Mine), Some(60)));
    assert_eq!(config.diff.presentation().mode, Mode::Unified);
    assert_eq!(
        config.keys.commands["next-hunk"],
        Sequence::all(&["]c", "F7"]).expect("the keys read")
    );
}

#[test]
fn a_misspelt_diff_setting_is_refused_with_its_line() {
    let error =
        Settings::read::<Config>(&fixture("misspelt-diff.toml")).expect_err("lyout is no setting");

    insta::assert_snapshot!(error.to_string().replace(env!("CARGO_MANIFEST_DIR"), "[crate]"));
}

#[test]
fn the_list_refreshes_every_minute_unless_told_how_often_or_never() {
    let every = |refresh| Config { refresh, ..Config::default() }.refreshes();

    assert_eq!(every(None), Some(Duration::from_mins(1)));
    assert_eq!(every(Some(15)), Some(Duration::from_secs(15)));
    assert_eq!(every(Some(0)), None);
}

#[test]
fn the_settings_page_lists_gleans_settings_then_sifts() {
    let effective = Config {
        filter: Some(Listing::Open),
        refresh: Some(60),
        labels: Some(Labels::Dots),
        diff: sift::config::Config::default().resolved(),
        ..Config::default()
    };
    let values = Values {
        effective: Settings::serialized(&effective).expect("a config is a table").table().clone(),
        ..Values::default()
    };
    let keymap = command::keymap();
    let mut page =
        Page::new(sections(), values, keymap, keys::Rebindings::default(), Styles::default());

    let mut terminal = Terminal::new(TestBackend::new(110, 24)).expect("test backend starts");
    terminal.draw(|frame| frame.render_widget(&mut page, frame.area())).expect("draw succeeds");
    let buffer = terminal.backend().buffer();
    let mut screen = String::new();
    for y in 0..buffer.area().height {
        let line: String =
            (0..buffer.area().width).map(|x| buffer[(x, y)].symbol().to_owned()).collect();
        writeln!(screen, "{}", line.trim_end()).expect("writing to a String cannot fail");
    }

    insta::assert_snapshot!(screen);
}

#[test]
fn settings_left_unset_resolve_to_what_glean_does_without_them() {
    let resolved = Config::default().resolved();

    assert_eq!((resolved.filter, resolved.refresh), (Some(Listing::Open), Some(60)));
    assert_eq!(resolved.labels, Some(Labels::Dots));
    assert_eq!(resolved.diff, sift::config::Config::default().resolved());

    let set = Config { refresh: Some(0), labels: Some(Labels::Names), ..Config::default() };
    assert_eq!((set.resolved().refresh, set.resolved().labels), (Some(0), Some(Labels::Names)));
}
