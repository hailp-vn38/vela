//! Parsing of due times and cron expressions.
use crate::{ErrorCode, OrchestratorError};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use cron::Schedule;
use std::str::FromStr;

fn invalid(message: String) -> OrchestratorError {
    OrchestratorError::new(ErrorCode::InvalidInput, message)
}

pub(crate) fn parse_timezone(name: &str) -> Result<Tz, OrchestratorError> {
    Tz::from_str(name.trim()).map_err(|_| invalid(format!("invalid timezone '{name}'")))
}

/// RFC 3339, epoch milliseconds, or a local time in `tz`.
pub(crate) fn parse_due_at_ms(raw: &str, tz: Tz) -> Result<i64, OrchestratorError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(invalid("due_at must not be empty".to_owned()));
    }
    if let Ok(epoch_ms) = text.parse::<i64>() {
        return Ok(epoch_ms);
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(text) {
        return Ok(dt.timestamp_millis());
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, format)
            && let Some(local) = tz.from_local_datetime(&naive).earliest()
        {
            return Ok(local.timestamp_millis());
        }
    }
    Err(invalid(format!(
        "invalid due_at '{text}': expected ISO-8601 such as '2026-10-22T09:00:00+07:00'"
    )))
}

/// Normalizes `expr` and returns the first fire time strictly after `after_ms`, evaluated in
/// `tz`. A 5-field Unix expression gets a leading seconds field of `0`.
pub(crate) fn next_cron_ms(
    expr: &str,
    tz: Tz,
    after_ms: i64,
) -> Result<(String, i64), OrchestratorError> {
    let text = expr.trim();
    let normalized = match text.split_whitespace().count() {
        5 => format!("0 {text}"),
        6 | 7 => text.to_owned(),
        _ => {
            return Err(invalid(format!(
                "invalid cron expression '{text}': expected 5 or 6 fields"
            )));
        }
    };
    let schedule = Schedule::from_str(&normalized)
        .map_err(|e| invalid(format!("invalid cron expression '{text}': {e}")))?;
    let base = Utc
        .timestamp_millis_opt(after_ms)
        .single()
        .ok_or_else(|| invalid(format!("timestamp {after_ms} is out of range")))?
        .with_timezone(&tz);
    let next = schedule
        .after(&base)
        .next()
        .ok_or_else(|| invalid(format!("cron expression '{text}' has no upcoming time")))?;
    Ok((text.to_owned(), next.timestamp_millis()))
}
