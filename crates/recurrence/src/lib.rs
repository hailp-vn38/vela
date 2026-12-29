//! When a repeating schedule runs next. Pure computation: the caller supplies the time and
//! decides what a run does, how missed runs are handled and what is persisted.
use croner::{
    Cron,
    parser::{CronParser, Seconds, Year},
};
use jiff::{Timestamp, tz::TimeZone};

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
    schedule: Cron,
    timezone: TimeZone,
}

impl Recurrence {
    pub fn parse(expr: &str, timezone: &str) -> Result<Self, RecurrenceError> {
        let timezone = TimeZone::get(timezone.trim())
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
        let months = short_month_names(fields[4]);
        fields[4] = &months;
        let schedule = CronParser::builder()
            .seconds(Seconds::Required)
            .year(Year::Optional)
            .dom_and_dow(true)
            .sloppy_ranges(true)
            .build()
            .parse(&fields.join(" "))
            .map_err(|error| invalid(error.to_string()))?;
        Ok(Self { schedule, timezone })
    }

    /// The first run strictly after `after`; `None` when the expression has no more runs.
    pub fn next_after(&self, after: Timestamp) -> Option<Timestamp> {
        self.schedule
            .find_next_occurrence(&after.to_zoned_datetime(self.timezone.clone()), false)
            .ok()
            .map(|next| next.timestamp())
    }
}

/// `January` as `jan`: the cron parser only knows the short names.
fn short_month_names(field: &str) -> String {
    const NAMES: [&str; 11] = [
        "january",
        "february",
        "march",
        "april",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    NAMES
        .iter()
        .fold(field.to_ascii_lowercase(), |field, name| {
            field.replace(name, &name[..3])
        })
}

#[cfg(test)]
mod tests;
