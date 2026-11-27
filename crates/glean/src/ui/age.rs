//! How long ago something happened, in the words a row of a list has room for.

use jiff::tz::TimeZone;
use jiff::{Timestamp, Unit};

pub fn ago(then: Timestamp, now: Timestamp) -> String {
    let then = then.to_zoned_datetime(TimeZone::UTC);
    let now = now.to_zoned_datetime(TimeZone::UTC);
    let Ok(elapsed) = then.until((Unit::Year, &now)) else {
        return "just now".to_owned();
    };

    let days = i64::from(elapsed.get_days());
    let counted = [
        (i64::from(elapsed.get_years()), "year", Some("last year")),
        (i64::from(elapsed.get_months()), "month", Some("last month")),
        (days / 7, "week", Some("last week")),
        (days, "day", Some("yesterday")),
        (i64::from(elapsed.get_hours()), "hour", None),
        (elapsed.get_minutes(), "minute", None),
    ];
    match counted.into_iter().find(|(count, ..)| *count > 0) {
        Some((1, _, Some(once))) => once.to_owned(),
        Some((1, unit, None)) => format!("1 {unit} ago"),
        Some((count, unit, _)) => format!("{count} {unit}s ago"),
        None => "just now".to_owned(),
    }
}
