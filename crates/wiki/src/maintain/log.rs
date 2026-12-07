//! `wiki/log.md`: chronological record, `## [YYYY-MM-DD HH:MM] <action> | <title>`.

use super::Maintain;
use super::clock;
use crate::WikiError;
use serde::{Deserialize, Serialize};

const LOG_PATH: &str = "wiki/log.md";

const HEADER: &str = "---\ntitle: \"Wiki Activity Log\"\ncategory: \"system\"\ntags:\n  - \"wiki/system\"\n  - \"wiki/log\"\n---\n\n# Wiki Evolution Log\n\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogAction {
    Init,
    Ingest,
    Query,
    Lint,
    Update,
    Custom,
}

impl LogAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Ingest => "ingest",
            Self::Query => "query",
            Self::Lint => "lint",
            Self::Update => "update",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewLogEntry {
    pub action: LogAction,
    pub title: String,
    pub details: Vec<String>,
}

/// An entry parsed back from `wiki/log.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub action: String,
    pub title: String,
    pub details: Vec<String>,
}

impl Maintain<'_> {
    /// Append `entry` to `wiki/log.md`, creating the file when missing.
    pub fn append_log(&self, entry: NewLogEntry) -> Result<(), WikiError> {
        let mut text = match self.files.read(LOG_PATH) {
            Ok(page) => page.content,
            Err(WikiError::NotFound(_)) => HEADER.to_string(),
            Err(error) => return Err(error),
        };
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!(
            "## [{}] {} | {}\n",
            clock::log_timestamp(),
            entry.action.as_str(),
            entry.title.trim()
        ));
        for detail in &entry.details {
            text.push_str(&format!("- {}\n", detail.trim()));
        }
        text.push('\n');
        self.files.write(LOG_PATH, &text, None)?;
        Ok(())
    }

    /// The newest `limit` entries, newest first; `0` means all.
    pub fn recent_logs(&self, limit: usize) -> Result<Vec<LogEntry>, WikiError> {
        match self.files.read(LOG_PATH) {
            Ok(page) => Ok(parse_entries(&page.content, limit)),
            Err(WikiError::NotFound(_)) => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }
}

fn parse_entries(text: &str, limit: usize) -> Vec<LogEntry> {
    let mut entries: Vec<LogEntry> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## [") {
            let Some((timestamp, after)) = rest.split_once(']') else {
                continue;
            };
            let (action, title) = match after.split_once('|') {
                Some((action, title)) => (action.trim(), title.trim()),
                None => ("log", after.trim()),
            };
            entries.push(LogEntry {
                timestamp: timestamp.trim().to_string(),
                action: action.to_string(),
                title: title.to_string(),
                details: Vec::new(),
            });
        } else if let Some(entry) = entries.last_mut() {
            if let Some(bullet) = trimmed.strip_prefix("- ") {
                entry.details.push(bullet.trim().to_string());
            } else if !trimmed.is_empty() {
                entry.details.push(trimmed.to_string());
            }
        }
    }
    entries.reverse();
    if limit > 0 {
        entries.truncate(limit);
    }
    entries
}
