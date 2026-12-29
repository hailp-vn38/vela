use super::*;
use jiff::{SignedDuration, civil::date};

fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> Timestamp {
    let local = date(y, mo, d).at(h, mi, 0, 0);
    TimeZone::UTC.to_timestamp(local).unwrap()
}

/// Days of the week (Sunday is 0) `field` runs on.
fn days(field: &str) -> Vec<i8> {
    let recurrence = Recurrence::parse(&format!("0 8 * * {field}"), "UTC").unwrap();
    // 2026-01-04 is a Sunday.
    let mut after = utc(2026, 1, 4, 0, 0);
    let mut days = Vec::new();
    loop {
        after = recurrence.next_after(after).unwrap();
        if after >= utc(2026, 1, 11, 0, 0) {
            return days;
        }
        let day = after.to_zoned_datetime(TimeZone::UTC).weekday();
        days.push(day.to_sunday_zero_offset());
    }
}

#[test]
fn days_of_the_week_use_unix_numbering() {
    for (field, expected) in [
        ("0", vec![0]),
        ("7", vec![0]),
        ("1", vec![1]),
        ("1-5", vec![1, 2, 3, 4, 5]),
        ("0,6", vec![0, 6]),
        ("5-7", vec![0, 5, 6]),
        ("0-7", vec![0, 1, 2, 3, 4, 5, 6]),
        ("*/2", vec![0, 2, 4, 6]),
        ("1-5/2", vec![1, 3, 5]),
        ("2/2", vec![2, 4, 6]),
        ("MON", vec![1]),
        ("mon-fri", vec![1, 2, 3, 4, 5]),
        ("SAT-SUN", vec![0, 6]),
        ("*", vec![0, 1, 2, 3, 4, 5, 6]),
        ("?", vec![0, 1, 2, 3, 4, 5, 6]),
    ] {
        assert_eq!(days(field), expected, "{field}");
    }
}

#[test]
fn six_and_seven_fields_use_the_same_numbering() {
    let after = utc(2026, 1, 4, 0, 0);
    for expr in ["30 0 8 * * 1", "30 0 8 * * 1 2026"] {
        let next = Recurrence::parse(expr, "UTC").unwrap().next_after(after);
        assert_eq!(
            next,
            Some(utc(2026, 1, 5, 8, 0) + SignedDuration::from_secs(30))
        );
    }
}

#[test]
fn the_day_is_the_local_one_and_the_bound_is_exclusive() {
    // Monday 06:00 in Ho Chi Minh is Sunday 23:00 UTC.
    let recurrence = Recurrence::parse("0 6 * * 1", "Asia/Ho_Chi_Minh").unwrap();
    let monday = utc(2026, 1, 4, 23, 0);
    assert_eq!(recurrence.next_after(utc(2026, 1, 4, 0, 0)), Some(monday));
    assert_eq!(recurrence.next_after(monday), Some(utc(2026, 1, 11, 23, 0)));
}

#[test]
fn a_time_skipped_by_daylight_saving_runs_right_after_it() {
    // 02:00-03:00 does not exist in New York on 2026-03-08.
    let recurrence = Recurrence::parse("30 2 * * *", "America/New_York").unwrap();
    let next = recurrence.next_after(utc(2026, 3, 8, 0, 0));
    assert_eq!(next, Some(utc(2026, 3, 8, 7, 0)));
}

#[test]
fn months_accept_short_and_full_names() {
    for month in ["9", "sep", "September"] {
        let recurrence = Recurrence::parse(&format!("0 8 1 {month} *"), "UTC").unwrap();
        let next = recurrence.next_after(utc(2026, 1, 1, 0, 0));
        assert_eq!(next, Some(utc(2026, 9, 1, 8, 0)), "{month}");
    }
}

#[test]
fn an_exhausted_expression_has_no_next_run() {
    let recurrence = Recurrence::parse("0 0 8 1 1 * 2025", "UTC").unwrap();
    assert_eq!(recurrence.next_after(utc(2026, 1, 1, 0, 0)), None);
}

#[test]
fn invalid_input_is_rejected() {
    for expr in [
        "",
        "* *",
        "not a cron",
        "61 * * * *",
        "0 8 * * 8",
        "0 8 * * 1,",
        "0 8 * * */0",
        "0 8 * * 1-",
        "0 8 * * xyz",
    ] {
        assert!(
            matches!(
                Recurrence::parse(expr, "UTC"),
                Err(RecurrenceError::Expression { .. })
            ),
            "{expr}"
        );
    }
    assert_eq!(
        Recurrence::parse("0 8 * * *", "Mars/Base").unwrap_err(),
        RecurrenceError::Timezone("Mars/Base".into())
    );
}
