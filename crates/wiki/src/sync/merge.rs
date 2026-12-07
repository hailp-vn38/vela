//! Pure helpers for merge results: path mapping, conflict-copy names, dates.

use crate::DocPath;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// `Some(vault-relative string)` when `path` is a Markdown page of the vault.
pub(super) fn doc_path_for(path: &Path) -> Option<String> {
    DocPath::parse(path.to_str()?)
        .ok()
        .map(|doc| doc.to_vault_string())
}

pub(super) fn conflict_copy_path(root: &Path, relative: &Path, date: &str, host: &str) -> PathBuf {
    let parent = relative.parent().unwrap_or_else(|| Path::new("."));
    let file_stem = relative
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or("page");
    let extension = relative.extension().and_then(OsStr::to_str).unwrap_or("md");
    let base = format!("{file_stem} (conflict {date} {host})");
    let mut candidate = parent.join(format!("{base}.{extension}"));
    let mut suffix = 2;
    while root.join(&candidate).exists() {
        candidate = parent.join(format!("{base} {suffix}.{extension}"));
        suffix += 1;
    }
    candidate
}

pub(super) fn safe_filename_part(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '-'
            }
        })
        .collect();
    let sanitized = sanitized.trim_matches(['-', '.']);
    if sanitized.is_empty() {
        "remote".into()
    } else {
        sanitized.to_string()
    }
}

pub(super) fn utc_date(time: SystemTime) -> String {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (seconds / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Vault-relative paths of conflict copies under `<root>/<scope_dir>`.
pub(super) fn collect_conflict_copies(root: &Path, scope_dir: &str, copies: &mut Vec<String>) {
    collect(root, &root.join(scope_dir), copies);
}

fn collect(root: &Path, directory: &Path, copies: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, copies);
        } else if path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.contains(" (conflict "))
            && let Ok(relative) = path.strip_prefix(root)
            && let Some(doc) = doc_path_for(relative)
        {
            copies.push(doc);
        }
    }
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
