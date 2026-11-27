//! That a row of tabs draws the chosen one apart, and knows which tab a click landed on.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;
use tabs::{Styles, Tab, Tabs};

fn row() -> Tabs {
    Tabs {
        tabs: vec![
            Tab::new("Open").count("20"),
            Tab::new("Mine").count("3"),
            Tab::new("Commits").count("4").inert(),
            Tab::new("Closed"),
        ],
        chosen: 1,
        styles: Styles { chosen: Style::new().bg(Color::Blue), ..Styles::default() },
    }
}

fn drawn(tabs: &Tabs, area: Rect) -> (String, Buffer) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, area.right(), area.bottom()));
    tabs.render(area, &mut buffer);
    let text: String = (0..area.right()).map(|x| buffer[(x, area.y)].symbol()).collect();

    (text, buffer)
}

#[test]
fn each_tab_is_its_name_and_its_count_with_the_chosen_one_capped() {
    let (text, _) = drawn(&row(), Rect::new(0, 0, 50, 1));

    assert_eq!(text.trim_end(), "  Open 20  \u{e0b6} Mine 3 \u{e0b4}  Commits 4    Closed");
}

#[test]
fn only_the_chosen_tab_is_filled() {
    let (_, buffer) = drawn(&row(), Rect::new(0, 0, 50, 1));
    let filled: Vec<u16> = (0..50).filter(|x| buffer[(*x, 0)].bg == Color::Blue).collect();

    assert_eq!(filled, (12..=19).collect::<Vec<u16>>());
}

#[test]
fn a_click_lands_on_the_tab_under_it() {
    let tabs = row();
    let area = Rect::new(4, 2, 50, 1);

    assert_eq!(tabs.at(area, 4, 2), Some(0));
    assert_eq!(tabs.at(area, 14, 2), Some(0));
    assert_eq!(tabs.at(area, 15, 2), Some(1));
    assert_eq!(tabs.at(area, 43, 2), Some(3));
}

#[test]
fn a_click_off_the_row_or_on_an_inert_tab_lands_on_nothing() {
    let tabs = row();
    let area = Rect::new(4, 2, 50, 1);

    assert_eq!(tabs.at(area, 15, 1), None);
    assert_eq!(tabs.at(area, 3, 2), None);
    assert_eq!(tabs.at(area, 30, 2), None);
    assert_eq!(tabs.at(area, 52, 2), None);
}

#[test]
fn the_row_is_as_wide_as_its_tabs() {
    let tabs = row();
    let (text, _) = drawn(&tabs, Rect::new(0, 0, 60, 1));

    assert_eq!(usize::from(tabs.width()), text.trim_end().chars().count() + 2);
}

#[test]
fn a_row_wider_than_its_room_is_cut_at_the_edge() {
    let (text, _) = drawn(&row(), Rect::new(0, 0, 14, 1));

    assert_eq!(text.chars().count(), 14);
}
