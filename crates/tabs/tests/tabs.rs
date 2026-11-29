//! That a row of tabs draws the chosen one as a box open onto the rule, and knows which tab a click landed on.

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
        inset: 1,
        styles: Styles { chosen: Style::new().bg(Color::Blue), ..Styles::default() },
    }
}

fn drawn(tabs: &Tabs, area: Rect) -> (Vec<String>, Buffer) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, area.right(), area.bottom()));
    tabs.render(area, &mut buffer);
    let rows = (area.y..area.bottom())
        .map(|y| {
            let row: String = (0..area.right()).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect();

    (rows, buffer)
}

#[test]
fn the_chosen_tab_is_a_box_that_opens_onto_the_rule_under_the_row() {
    let (rows, _) = drawn(&row(), Rect::new(0, 0, 44, 3));

    assert_eq!(
        rows,
        [
            "            ╭────────╮",
            "   Open 20  │ Mine 3 │  Commits 4    Closed",
            "────────────╯        ╰──────────────────────",
        ]
    );
}

#[test]
fn only_the_chosen_tabs_name_is_filled() {
    let (_, buffer) = drawn(&row(), Rect::new(0, 0, 50, 3));
    let filled: Vec<(u16, u16)> = (0..3)
        .flat_map(|y| (0..50).map(move |x| (x, y)))
        .filter(|place| buffer[*place].bg == Color::Blue)
        .collect();

    assert_eq!(filled, (13..=20).map(|x| (x, 1)).collect::<Vec<_>>());
}

#[test]
fn the_first_tab_chosen_with_no_inset_starts_the_rule() {
    let tabs = Tabs { chosen: 0, inset: 0, ..row() };
    let (rows, _) = drawn(&tabs, Rect::new(0, 0, 20, 3));

    assert_eq!(rows[0], "╭─────────╮");
    assert_eq!(rows[2], "╯         ╰─────────");
}

#[test]
fn a_click_lands_on_the_tab_whose_name_is_under_it() {
    let tabs = row();
    let area = Rect::new(4, 2, 50, 3);

    assert_eq!(tabs.at(area, 5, 3), Some(0));
    assert_eq!(tabs.at(area, 15, 3), Some(0));
    assert_eq!(tabs.at(area, 16, 3), Some(1));
    assert_eq!(tabs.at(area, 44, 3), Some(3));
}

#[test]
fn a_click_off_the_tabs_or_on_an_inert_tab_lands_on_nothing() {
    let tabs = row();
    let area = Rect::new(4, 2, 50, 3);

    assert_eq!(tabs.at(area, 16, 2), None);
    assert_eq!(tabs.at(area, 16, 4), None);
    assert_eq!(tabs.at(area, 4, 3), None);
    assert_eq!(tabs.at(area, 31, 3), None);
    assert_eq!(tabs.at(area, 53, 3), None);
}

#[test]
fn the_row_is_as_wide_as_its_tabs() {
    let tabs = row();
    let (rows, _) = drawn(&tabs, Rect::new(0, 0, 60, 3));

    assert_eq!(usize::from(tabs.width()), rows[1].chars().count() - 1 + 2);
}

#[test]
fn a_row_wider_than_its_room_is_cut_at_the_edge() {
    let (rows, _) = drawn(&row(), Rect::new(0, 0, 14, 3));

    assert!(rows.iter().all(|row| row.chars().count() <= 14));
    assert_eq!(rows[2], "────────────╯");
}

#[test]
fn with_one_row_to_draw_in_only_the_names_are_drawn() {
    let (rows, _) = drawn(&row(), Rect::new(0, 0, 44, 1));

    assert_eq!(rows, ["   Open 20  │ Mine 3 │  Commits 4    Closed"]);
}
