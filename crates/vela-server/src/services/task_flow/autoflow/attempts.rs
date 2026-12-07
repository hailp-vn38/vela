//! Attempts per source and quarantine (spec D9 items 7 and 8). Nothing is stored for attempts:
//! they are counted from the Tasks that carry the source's `dedupe_key`.

use std::path::Path;

use orchestrator::{ScopeFilter, TaskFilter, TaskStatus};

use super::{AutoFlow, FlowError, MAX_SOURCE_ATTEMPTS, plan};

pub(super) fn dedupe_key(source_path: &str) -> String {
    format!("ingest:{source_path}")
}

/// Key of the synthesis Task: only one runs at a time.
pub(super) const SYNTHESIS_DEDUPE_KEY: &str = "autoflow:synthesis";

/// The failure is the model provider's, not the source's.
pub(super) fn is_provider_fault(error_code: Option<&str>) -> bool {
    error_code.is_some_and(|code| {
        code.starts_with("PROVIDER_")
            || code.starts_with("MODEL_")
            || code == "RECOVERY_ATTEMPTS_EXHAUSTED"
    })
}

fn modified_ms(vault_dir: &Path, source_path: &str) -> i64 {
    std::fs::metadata(vault_dir.join(source_path))
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

/// Attempts at `source_path` since the file last changed or an operator released it. A finished
/// Task counts when it failed for a reason that is not the provider's, or when it completed while
/// the source is (`pending_now`) still pending.
pub(super) async fn count(
    flow: &AutoFlow,
    source_path: &str,
    pending_now: bool,
) -> Result<usize, FlowError> {
    let released = flow.ledger.released_at_ms(source_path).await?.unwrap_or(0);
    let since = modified_ms(&flow.vault_dir, source_path).max(released);
    let mut filter = TaskFilter {
        dedupe_key: Some(dedupe_key(source_path)),
        scope: ScopeFilter::Any,
        ..Default::default()
    };
    let mut attempts = 0;
    loop {
        let page = flow.orchestrator.tasks().list(&filter).await?;
        attempts += page
            .items
            .iter()
            .filter(|task| task.finished_at.is_some_and(|finished| finished > since))
            .filter(|task| match task.status {
                TaskStatus::Completed => pending_now,
                status if status.is_terminal() => !is_provider_fault(task.error_code.as_deref()),
                _ => false,
            })
            .count();
        match page.next_cursor {
            Some(cursor) => filter.cursor = Some(cursor),
            None => return Ok(attempts),
        }
    }
}

/// Pending sources, not deferred, that reached `MAX_SOURCE_ATTEMPTS`.
pub(super) async fn quarantined_sources(flow: &AutoFlow) -> Result<Vec<String>, FlowError> {
    let state = plan::on_wiki(&flow.wiki, |wiki| wiki.maintain().ingest_state()).await?;
    let deferred = plan::deferred_paths(flow).await?;
    let mut quarantined = Vec::new();
    for source in state
        .pending
        .into_iter()
        .filter(|s| !deferred.contains(&s.path))
    {
        if count(flow, &source.path, true).await? >= MAX_SOURCE_ATTEMPTS {
            quarantined.push(source.path);
        }
    }
    Ok(quarantined)
}

/// Starts the count of `source_path` over. Returns `false` when it is not quarantined. No Task is
/// deleted: only the release time moves the window.
pub(super) async fn release(flow: &AutoFlow, source_path: &str) -> Result<bool, FlowError> {
    if !quarantined_sources(flow)
        .await?
        .iter()
        .any(|p| p == source_path)
    {
        return Ok(false);
    }
    flow.ledger.release_source(source_path).await?;
    flow.shared.notify.notify_one();
    Ok(true)
}
