use super::time::*;
use jiff::{civil::date, tz::TimeZone};

fn ms(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> i64 {
    TimeZone::UTC
        .to_timestamp(date(y, mo, d).at(h, mi, 0, 0))
        .unwrap()
        .as_millisecond()
}

#[test]
fn cron_next_due_follows_timezone() {
    let hcm = "Asia/Ho_Chi_Minh";
    // 2026-01-01 00:00 UTC is 07:00 in Ho Chi Minh, so 08:00 local is 01:00 UTC the same day.
    let next = next_cron_ms("0 8 * * *", hcm, ms(2026, 1, 1, 0, 0)).unwrap();
    assert_eq!(next, ms(2026, 1, 1, 1, 0));
    // After 08:00 local the next fire is the following day.
    let next = next_cron_ms("0 8 * * *", hcm, ms(2026, 1, 1, 1, 0)).unwrap();
    assert_eq!(next, ms(2026, 1, 2, 1, 0));
    let utc = "UTC";
    let next = next_cron_ms("0 8 * * *", utc, ms(2026, 1, 1, 0, 0)).unwrap();
    assert_eq!(next, ms(2026, 1, 1, 8, 0));
}

#[test]
fn cron_monday_is_monday() {
    // 2026-01-01 is a Thursday.
    let next = next_cron_ms("0 8 * * 1", "UTC", ms(2026, 1, 1, 0, 0)).unwrap();
    assert_eq!(next, ms(2026, 1, 5, 8, 0));
}

#[test]
fn cron_accepts_six_fields_and_rejects_garbage() {
    let utc = "UTC";
    assert!(next_cron_ms("30 0 8 * * *", utc, 0).is_ok());
    assert!(next_cron_ms("* *", utc, 0).is_err());
    assert!(next_cron_ms("61 * * * *", utc, 0).is_err());
    assert!(next_cron_ms("0 8 * * *", "Mars/Base", 0).is_err());
    assert!(parse_timezone("Mars/Base").is_err());
}

#[test]
fn due_at_accepts_rfc3339_epoch_and_local_time() {
    let hcm = parse_timezone("Asia/Ho_Chi_Minh").unwrap();
    let want = ms(2026, 1, 1, 1, 0);
    assert_eq!(
        parse_due_at_ms("2026-01-01T08:00:00+07:00", &hcm).unwrap(),
        want
    );
    assert_eq!(parse_due_at_ms(&want.to_string(), &hcm).unwrap(), want);
    assert_eq!(parse_due_at_ms("2026-01-01 08:00", &hcm).unwrap(), want);
    assert!(parse_due_at_ms("", &hcm).is_err());
    assert!(parse_due_at_ms("tomorrow", &hcm).is_err());
}
