use chrono::{DateTime, Days, LocalResult, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::{NewsError, NewsSettings};

pub(crate) fn next_run_at(now: i64, settings: &NewsSettings) -> Result<i64, NewsError> {
    let timezone = settings
        .timezone
        .parse::<Tz>()
        .map_err(|_| NewsError::InvalidInput("invalid schedule timezone".into()))?;
    let now_utc = DateTime::<Utc>::from_timestamp(now, 0)
        .ok_or_else(|| NewsError::InvalidInput("invalid clock time".into()))?;
    let today = now_utc.with_timezone(&timezone).date_naive();
    let times = settings
        .refresh_times
        .iter()
        .map(|time| {
            NaiveTime::parse_from_str(time, "%H:%M")
                .map_err(|_| NewsError::InvalidInput("invalid refresh time".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;

    for offset in 0..=370 {
        let date = today
            .checked_add_days(Days::new(offset))
            .ok_or_else(|| NewsError::InvalidInput("schedule date overflow".into()))?;
        let mut next = None;
        for time in &times {
            let local = NaiveDateTime::new(date, *time);
            let timestamp = match timezone.from_local_datetime(&local) {
                LocalResult::Single(candidate) => Some(candidate.timestamp()),
                LocalResult::Ambiguous(first, second) => [first.timestamp(), second.timestamp()]
                    .into_iter()
                    .filter(|candidate| *candidate > now)
                    .min(),
                LocalResult::None => None,
            };
            if let Some(timestamp) = timestamp.filter(|timestamp| *timestamp > now) {
                next = Some(next.map_or(timestamp, |current: i64| current.min(timestamp)));
            }
        }
        if let Some(next) = next {
            return Ok(next);
        }
    }
    Err(NewsError::InvalidInput(
        "could not find a future refresh time".into(),
    ))
}
