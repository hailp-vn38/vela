use jiff::{
    Timestamp, ToSpan,
    civil::Time,
    tz::{AmbiguousOffset, TimeZone},
};

use crate::{NewsError, NewsSettings};

pub(crate) fn next_run_at(now: i64, settings: &NewsSettings) -> Result<i64, NewsError> {
    let timezone = TimeZone::get(&settings.timezone)
        .map_err(|_| NewsError::InvalidInput("invalid schedule timezone".into()))?;
    let now_utc = Timestamp::from_second(now)
        .map_err(|_| NewsError::InvalidInput("invalid clock time".into()))?;
    let today = timezone.to_datetime(now_utc).date();
    let times = settings
        .refresh_times
        .iter()
        .map(|time| {
            Time::strptime("%H:%M", time)
                .map_err(|_| NewsError::InvalidInput("invalid refresh time".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;

    for offset in 0..=370_i32 {
        let date = today
            .checked_add(offset.days())
            .map_err(|_| NewsError::InvalidInput("schedule date overflow".into()))?;
        let mut next = None;
        for time in &times {
            let local = timezone.to_ambiguous_timestamp(date.to_datetime(*time));
            // A time that occurs twice counts twice; one that does not occur is skipped.
            let candidates = match local.offset() {
                AmbiguousOffset::Gap { .. } => [None, None],
                _ => [local.earlier().ok(), local.later().ok()],
            };
            let timestamp = candidates
                .into_iter()
                .flatten()
                .map(Timestamp::as_second)
                .filter(|candidate| *candidate > now)
                .min();
            if let Some(timestamp) = timestamp {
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
