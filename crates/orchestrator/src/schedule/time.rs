//! Parsing of due times and cron expressions.
use crate::{ErrorCode, OrchestratorError};
use jiff::{
    Timestamp,
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone},
};
use recurrence::Recurrence;

fn invalid(message: String) -> OrchestratorError {
    OrchestratorError::new(ErrorCode::InvalidInput, message)
}

pub(crate) fn parse_timezone(name: &str) -> Result<TimeZone, OrchestratorError> {
    TimeZone::get(name.trim()).map_err(|_| invalid(format!("invalid timezone '{name}'")))
}

/// RFC 3339, epoch milliseconds, or a local time in `tz`.
pub(crate) fn parse_due_at_ms(raw: &str, tz: &TimeZone) -> Result<i64, OrchestratorError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(invalid("due_at must not be empty".to_owned()));
    }
    if let Ok(epoch_ms) = text.parse::<i64>() {
        return Ok(epoch_ms);
    }
    if let Ok(dt) = text.parse::<Timestamp>() {
        return Ok(dt.as_millisecond());
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(local) = DateTime::strptime(format, text)
            && let candidate = tz.to_ambiguous_timestamp(local)
            && !matches!(candidate.offset(), AmbiguousOffset::Gap { .. })
            && let Ok(time) = candidate.earlier()
        {
            return Ok(time.as_millisecond());
        }
    }
    Err(invalid(format!(
        "invalid due_at '{text}': expected ISO-8601 such as '2026-10-22T09:00:00+07:00'"
    )))
}

/// The first fire time of `expr` strictly after `after_ms`, evaluated in `timezone`.
pub(crate) fn next_cron_ms(
    expr: &str,
    timezone: &str,
    after_ms: i64,
) -> Result<i64, OrchestratorError> {
    let recurrence = Recurrence::parse(expr, timezone).map_err(|e| invalid(e.to_string()))?;
    let after = Timestamp::from_millisecond(after_ms)
        .map_err(|_| invalid(format!("timestamp {after_ms} is out of range")))?;
    let next = recurrence
        .next_after(after)
        .ok_or_else(|| invalid(format!("cron expression '{expr}' has no upcoming time")))?;
    Ok(next.as_millisecond())
}
