//! When a repeating schedule runs next. Pure computation: the caller supplies the time and
//! decides what a run does, how missed runs are handled and what is persisted.
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use cron::Schedule;
use std::str::FromStr;

mod weekday;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecurrenceError {
    #[error("invalid timezone '{0}'")]
    Timezone(String),
    #[error("invalid cron expression '{expr}': {reason}")]
    Expression { expr: String, reason: String },
}

/// A cron expression evaluated in one timezone.
///
/// Accepts 5 fields (Unix), 6 (seconds first) or 7 (seconds first, year last). Days of the week
/// are numbered as in Unix in every form: `0` and `7` are Sunday, `1` is Monday; names such as
/// `MON` also work. When both the day of the month and the day of the week are restricted, a run
/// needs both to match.
#[derive(Debug, Clone)]
pub struct Recurrence {
    schedule: Schedule,
    timezone: Tz,
}

impl Recurrence {
    pub fn parse(expr: &str, timezone: &str) -> Result<Self, RecurrenceError> {
        let timezone = Tz::from_str(timezone.trim())
            .map_err(|_| RecurrenceError::Timezone(timezone.to_owned()))?;
        let invalid = |reason: String| RecurrenceError::Expression {
            expr: expr.trim().to_owned(),
            reason,
        };
        let mut fields: Vec<&str> = expr.split_whitespace().collect();
        match fields.len() {
            5 => fields.insert(0, "0"),
            6 | 7 => {}
            _ => return Err(invalid("expected 5 to 7 fields".to_owned())),
        }
        let weekdays = weekday::from_unix(fields[5])
            .ok_or_else(|| invalid(format!("invalid day of the week '{}'", fields[5])))?;
        fields[5] = &weekdays;
        let schedule =
            Schedule::from_str(&fields.join(" ")).map_err(|error| invalid(error.to_string()))?;
        Ok(Self { schedule, timezone })
    }

    /// The first run strictly after `after`; `None` when the expression has no more runs.
    pub fn next_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.schedule
            .after(&after.with_timezone(&self.timezone))
            .next()
            .map(|next| next.with_timezone(&Utc))
    }
}

#[cfg(test)]
mod tests;
