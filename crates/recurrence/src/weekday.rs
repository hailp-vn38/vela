//! Day-of-week field: every accepted form to a plain list of days (Sunday is 0).

/// The same field as a list for the cron parser, or `None` when it is not valid.
pub(crate) fn from_unix(field: &str) -> Option<String> {
    if matches!(field, "*" | "?") {
        return Some(field.to_owned());
    }
    let mut selected = [false; 7];
    for item in field.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) => (range, Some(step.parse::<usize>().ok().filter(|s| *s > 0)?)),
            None => (item, None),
        };
        let (start, end) = if range == "*" {
            (0, 6)
        } else if let Some((start, end)) = range.split_once('-') {
            let (start, end) = (day(start)?, day(end)?);
            // `SAT-SUN` and `FRI-MON` run past the end of the week.
            (start, if end < start { end + 7 } else { end })
        } else {
            let start = day(range)?;
            (start, if step.is_some() { start.max(6) } else { start })
        };
        for day in (start..=end).step_by(step.unwrap_or(1)) {
            selected[day % 7] = true;
        }
    }
    let days: Vec<String> = (0..7)
        .filter(|day| selected[*day])
        .map(|day| day.to_string())
        .collect();
    Some(days.join(","))
}

fn day(text: &str) -> Option<usize> {
    match text.to_ascii_lowercase().as_str() {
        "sun" | "sunday" => Some(0),
        "mon" | "monday" => Some(1),
        "tue" | "tues" | "tuesday" => Some(2),
        "wed" | "wednesday" => Some(3),
        "thu" | "thurs" | "thursday" => Some(4),
        "fri" | "friday" => Some(5),
        "sat" | "saturday" => Some(6),
        number => number.parse().ok().filter(|day| *day <= 7),
    }
}
