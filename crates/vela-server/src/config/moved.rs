//! Config keys that moved to System settings on the Admin web (ADR 0173).

use super::ConfigError;

/// A whole table or a single key, as a dotted TOML path.
pub(super) const MOVED_KEYS: &[&str] = &[
    "llm.max_history_messages",
    "llm.max_tool_result_chars",
    "llm.tools",
    "mcp.result_delivery",
    "mcp.tool_policy",
    "speaker_recognition.similarity_threshold",
    "speaker_recognition.enrollment.min_clip_ms",
    "speaker_recognition.enrollment.max_clip_ms",
    "speaker_recognition.enrollment.min_speech_ms",
    "database.devices.enrollment.enabled",
    "database.devices.enrollment.transport",
    "database.devices.enrollment.code_ttl_seconds",
    "database.history.enabled",
    "database.history.retention_days",
    "device_push",
    "browser.crawl",
    "browser.site_auth",
    "browser.news",
    "api.inference_api_enabled",
    "vision.enabled",
    "system_mcp.enabled",
    "memory.enabled",
    "wiki.enabled",
    "orchestrator.enabled",
];

/// A moved key left in the file would silently lose to the stored value, so it stops startup and
/// the error names every one of them at once.
pub(super) fn reject_moved_keys(text: &str) -> Result<(), ConfigError> {
    let Ok(root) = toml::from_str::<toml::Table>(text) else {
        return Ok(()); // The typed parse reports the syntax error.
    };
    let found: Vec<&str> = MOVED_KEYS
        .iter()
        .copied()
        .filter(|path| {
            let mut parts = path.split('.');
            let first = parts.next().and_then(|key| root.get(key));
            parts
                .try_fold(first, |value, key| value.map(|value| value.get(key)))
                .flatten()
                .is_some()
        })
        .collect();
    if found.is_empty() {
        return Ok(());
    }
    Err(ConfigError::Validation(format!(
        "these keys moved to System settings on the Admin web (System > Settings); delete them from the config file and set them there: {}",
        found.join(", ")
    )))
}
