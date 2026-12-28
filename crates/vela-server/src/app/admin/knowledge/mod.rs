//! Admin HTTP handlers for Knowledge and Memory routes backed by `wiki::Wiki`
//! and `orchestrator::Orchestrator`.

mod ask;
mod conversations;
pub(in crate::app) mod events;
mod graph;
mod memory;
mod page_info;
mod pages;
pub(super) mod processing;
mod raw;
#[cfg(test)]
mod review_tests;
mod sources;
mod sync_http;
mod sync_settings_http;
#[cfg(test)]
mod sync_settings_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vault_sync_tests;

pub(in crate::app::admin) use ask::knowledge_ask;
pub(super) use conversations::{
    delete_knowledge_conversation, knowledge_conversation, knowledge_conversations,
    rename_knowledge_conversation,
};
pub(super) use events::knowledge_events;
pub(super) use graph::{knowledge_graph, knowledge_health, knowledge_rebuild};
pub(super) use memory::{
    DeviceVaultPurge, memory_create, memory_discard, memory_forget, memory_health, memory_pin,
    memory_profile, memory_profile_save, memory_read, memory_rebuild, memory_recall,
    memory_summary, memory_update,
};
pub(super) use pages::{
    knowledge_create, knowledge_publish, knowledge_read, knowledge_search, knowledge_update,
};
pub(super) use raw::{
    MAX_RAW_BATCH_BODY, knowledge_folder_create, knowledge_page_move, knowledge_raw_batch_create,
    knowledge_raw_create, knowledge_raw_import, knowledge_raw_move, knowledge_raw_read,
    knowledge_raw_update, knowledge_tree,
};
pub(super) use sources::{
    knowledge_chart_read, knowledge_import_source, knowledge_read_source, knowledge_sources,
};
pub(super) use sync_http::{knowledge_sync, knowledge_sync_now};
pub(super) use sync_settings_http::{
    knowledge_sync_configure, knowledge_sync_deploy_key, knowledge_sync_disable,
    knowledge_sync_test,
};

use super::*;
use ::wiki::{Wiki, WikiError};
pub(super) use page_info::{PageInfo, page_info, vault_path};
use sha2::{Digest, Sha256};

/// The shared `Wiki`, or `None` when knowledge is off or the vault could not open.
/// Knowledge is on exactly when the config wants the vault.
pub(super) async fn open_wiki(state: &AppState) -> Option<Wiki> {
    if !state.wiki_wanted() {
        return None;
    }
    if let Some(wiki) = state.knowledge.wiki.get() {
        return Some(wiki.clone());
    }
    let state = state.clone();
    tokio::task::spawn_blocking(move || state.get_or_init_wiki())
        .await
        .ok()
        .flatten()
}

pub(super) fn knowledge_unavailable(req: &Request) -> Response {
    error(
        req,
        StatusCode::SERVICE_UNAVAILABLE,
        "knowledge_unavailable",
    )
}

/// Runs a synchronous `wiki` call on the blocking pool.
pub(super) async fn blocking<T, F>(wiki: &Wiki, call: F) -> Result<T, WikiError>
where
    T: Send + 'static,
    F: FnOnce(&Wiki) -> Result<T, WikiError> + Send + 'static,
{
    let wiki = wiki.clone();
    tokio::task::spawn_blocking(move || call(&wiki))
        .await
        .unwrap_or_else(|join| Err(WikiError::Io(join.to_string())))
}

pub(super) fn wiki_error(req: &Request, err: WikiError) -> Response {
    match err {
        WikiError::NotFound(_) => error(req, StatusCode::NOT_FOUND, "not_found"),
        WikiError::InvalidPath(_) => error(req, StatusCode::BAD_REQUEST, "invalid_path"),
        WikiError::AlreadyExists(_) => error(req, StatusCode::CONFLICT, "file_exists"),
        WikiError::Conflict { .. } => error(req, StatusCode::CONFLICT, "revision_conflict"),
        _ => error(
            req,
            StatusCode::SERVICE_UNAVAILABLE,
            "knowledge_unavailable",
        ),
    }
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(super) async fn trigger_source_analysis(state: &AppState, rel_path: &str, body: &mut Value) {
    let ledger = crate::services::task_flow::collection_ledger(state.database.as_deref());
    if let Some(ref orch) = state.background.orchestrator
        && let Ok(task) =
            crate::services::task_flow::submit_wiki_source_analysis(orch, ledger.as_ref(), rel_path)
                .await
    {
        expect_review(state, &task, rel_path).await;
        body["analysis"] = serde_json::json!({
            "job_id": task.id,
            "session_id": task.session_id,
            "turn_id": task.latest_turn_id,
            "replayed": false,
        });
    }
    if let Some(ref notify) = state.background.autoflow_notify {
        notify.notify_one();
    }
}

/// The source an operator had ingested gets a review, unless `task` is another source's.
async fn expect_review(state: &AppState, task: &orchestrator::Task, rel_path: &str) {
    if let Some(autoflow) = &state.background.autoflow
        && task.references.iter().any(|path| path == rel_path)
        && let Err(error) = autoflow.expect_review(rel_path).await
    {
        tracing::warn!(event = "wiki_review_queue_failed", %error);
    }
}

pub(super) fn format_wiki_markdown(title: &str, body: &str, source_ref: Option<&str>) -> String {
    let normalized_body = crate::tools::knowledge_mcp::normalize_wiki_markdown_tables(body);
    if normalized_body.trim_start().starts_with("---") {
        return normalized_body;
    }
    let mut out = format!("---\ntitle: \"{}\"\n", title.replace('"', "\\\""));
    if let Some(src) = source_ref.filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("sources:\n  - \"[[{src}]]\"\n"));
    }
    out.push_str("---\n\n");
    if !normalized_body.trim_start().starts_with("# ") {
        out.push_str(&format!("# {title}\n\n"));
    }
    out.push_str(&normalized_body);
    out
}
