//! That a moment in the past is named the way GitHub names it.

use glean::ui::ago;
use jiff::{SignedDuration, Timestamp};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn moment(written: &str) -> Timestamp {
    written.parse().expect("the test spells its moment right")
}

fn after(seconds: i64) -> String {
    let then = moment("2026-06-10T09:00:00Z");

    ago(then, then + SignedDuration::from_secs(seconds))
}

#[test]
fn under_a_minute_is_just_now() {
    assert_eq!(after(0), "just now");
    assert_eq!(after(59), "just now");
}

#[test]
fn minutes_and_hours_are_counted() {
    assert_eq!(after(MINUTE), "1 minute ago");
    assert_eq!(after(59 * MINUTE), "59 minutes ago");
    assert_eq!(after(HOUR), "1 hour ago");
    assert_eq!(after(23 * HOUR), "23 hours ago");
}

#[test]
fn one_of_anything_longer_has_a_name_of_its_own() {
    assert_eq!(after(DAY), "yesterday");
    assert_eq!(after(7 * DAY), "last week");
    assert_eq!(after(31 * DAY), "last month");
    assert_eq!(after(366 * DAY), "last year");
}

#[test]
fn a_count_takes_the_largest_unit_that_fits() {
    assert_eq!(after(3 * DAY), "3 days ago");
    assert_eq!(after(20 * DAY), "2 weeks ago");
    assert_eq!(after(100 * DAY), "3 months ago");
    assert_eq!(after(800 * DAY), "2 years ago");
}

#[test]
fn months_are_the_calendars_own_however_many_days_they_hold() {
    assert_eq!(ago(moment("2026-02-01T00:00:00Z"), moment("2026-03-01T00:00:00Z")), "last month");
    assert_eq!(ago(moment("2026-07-01T00:00:00Z"), moment("2026-07-31T00:00:00Z")), "4 weeks ago");
}

#[test]
fn a_moment_still_to_come_is_just_now() {
    let now = moment("2026-06-10T09:00:00Z");

    assert_eq!(ago(now + SignedDuration::from_hours(1), now), "just now");
}
