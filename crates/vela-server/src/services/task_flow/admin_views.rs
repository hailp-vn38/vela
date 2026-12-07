//! Admin-facing views derived from `orchestrator` types: artifact rows with a display kind,
//! the execution summary of a Task, and helpers over one session of its family.

use orchestrator::{
    ArtifactRole, FamilyArtifact, FamilySnapshot, InvocationSnapshot, InvocationStatus,
    MessageRole, RunStatus, SessionSnapshot, Task,
};
use serde::Serialize;
use serde_json::Value;

use super::artifact_kind::TaskArtifactKind;
use super::wiki_agents::is_wiki_task;

/// Flow the Admin Web groups a Task under.
pub(crate) fn flow_id_of(task: &Task) -> &'static str {
    if is_wiki_task(task) { "wiki" } else { "daily" }
}

/// One artifact of a Task as the Admin contract shows it.
#[derive(Debug, Clone)]
pub(crate) struct ArtifactView {
    pub id: String,
    pub task_id: String,
    pub name: String,
    pub mime_type: String,
    pub kind: TaskArtifactKind,
    pub role: ArtifactRole,
    pub size_bytes: u64,
    pub sha256: String,
    pub producer_session_id: String,
    pub producer_agent_id: String,
    pub producer_tool_name: Option<String>,
    pub producer_invocation_id: Option<String>,
    pub turn_id: String,
    /// Unix seconds.
    pub created_at: i64,
}

impl ArtifactView {
    pub(crate) fn new(task_id: &str, family: &FamilyArtifact) -> Self {
        let art = &family.artifact;
        Self {
            id: art.id.clone(),
            task_id: task_id.to_owned(),
            name: art.name.clone(),
            mime_type: art.mime_type.clone(),
            kind: TaskArtifactKind::from_mime_and_name(&art.mime_type, &art.name),
            role: art.role,
            size_bytes: art.size_bytes,
            sha256: art.sha256.clone(),
            producer_session_id: family.producer_session_id.clone(),
            producer_agent_id: family.producer_agent_id.clone(),
            producer_tool_name: family.producer_tool_name.clone(),
            producer_invocation_id: family.producer_invocation_id.clone(),
            turn_id: family.turn_id.clone(),
            created_at: family.created_at,
        }
    }
}

/// Counters across the whole agent tree of a Task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct ExecutionSummary {
    pub total_agents: usize,
    pub subagent_count: usize,
    pub active_agents: Vec<String>,
    pub total_steps: u32,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_tokens: u64,
    pub total_tool_calls: usize,
    pub succeeded_tool_calls: usize,
    pub failed_tool_calls: usize,
    pub failed_error_codes: Vec<String>,
    pub sources_written: Vec<String>,
    pub wiki_pages_written: Vec<String>,
    pub total_artifacts: usize,
    pub primary_artifacts: usize,
    pub report_artifacts: usize,
    pub image_artifacts: usize,
    pub video_artifacts: usize,
    pub audio_artifacts: usize,
    pub artifact_ids: Vec<String>,
    pub last_lint_healthy: Option<bool>,
    pub children_truncated: bool,
}

impl ExecutionSummary {
    pub(crate) fn new(family: &FamilySnapshot, artifacts: &[ArtifactView]) -> Self {
        let subagent_count = family.children.len();
        let mut summary = Self {
            total_agents: 1 + subagent_count,
            subagent_count,
            children_truncated: family.children_truncated,
            ..Self::default()
        };
        for session in family.sessions() {
            summary.total_tool_calls = summary
                .total_tool_calls
                .saturating_add(session.invocations.len());
            for inv in &session.invocations {
                summary.record_invocation(inv);
            }
            if let Some(run) = &session.latest_run {
                if !run.status.is_terminal() && !summary.active_agents.contains(&session.agent_id) {
                    summary.active_agents.push(session.agent_id.clone());
                }
                summary.total_steps = summary.total_steps.saturating_add(run.steps);
                summary.total_input_tokens =
                    summary.total_input_tokens.saturating_add(run.input_tokens);
                summary.total_output_tokens = summary
                    .total_output_tokens
                    .saturating_add(run.output_tokens);
            }
        }
        summary.total_tokens = summary
            .total_input_tokens
            .saturating_add(summary.total_output_tokens);
        summary.apply_artifacts(artifacts);
        summary
    }

    fn record_invocation(&mut self, inv: &InvocationSnapshot) {
        match inv.status {
            InvocationStatus::Completed => {
                self.succeeded_tool_calls += 1;
                if let Some(meta) = inv.result.as_ref().and_then(|r| r.get("metadata")) {
                    self.record_completed_metadata(meta);
                }
            }
            InvocationStatus::Failed => {
                self.failed_tool_calls += 1;
                if let Some(code) = &inv.error_code {
                    push_unique(&mut self.failed_error_codes, code);
                }
            }
            _ => {}
        }
    }

    fn record_completed_metadata(&mut self, meta: &Value) {
        if let Some(path) = meta.get("vault_rel_path").and_then(Value::as_str) {
            self.record_vault_path(path);
        }
        if let Some(path) = meta.get("wiki_rel_path").and_then(Value::as_str) {
            push_unique(&mut self.wiki_pages_written, path);
        }
        let flag = |key: &str| meta.get(key).and_then(Value::as_bool).unwrap_or(false);
        if (flag("mutating") || meta.get("content_hash").is_some())
            && !flag("deleted")
            && let Some(rel) = meta.get("rel_path").and_then(Value::as_str)
        {
            self.record_vault_path(rel);
        }
        if let Some(healthy) = meta.get("is_healthy").and_then(Value::as_bool) {
            self.last_lint_healthy = Some(healthy);
        }
        if let Some(id) = meta.get("artifact_id").and_then(Value::as_str) {
            push_unique(&mut self.artifact_ids, id);
        }
        for id in meta
            .get("artifact_ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            push_unique(&mut self.artifact_ids, id);
        }
    }

    fn apply_artifacts(&mut self, artifacts: &[ArtifactView]) {
        self.total_artifacts = artifacts.len();
        for art in artifacts {
            push_unique(&mut self.artifact_ids, &art.id);
            if art.role == ArtifactRole::Primary {
                self.primary_artifacts += 1;
            }
            match art.kind {
                TaskArtifactKind::Report => self.report_artifacts += 1,
                TaskArtifactKind::Image => self.image_artifacts += 1,
                TaskArtifactKind::Video => self.video_artifacts += 1,
                TaskArtifactKind::Audio => self.audio_artifacts += 1,
                _ => {}
            }
        }
    }

    fn record_vault_path(&mut self, path: &str) {
        if path.starts_with("sources/") {
            push_unique(&mut self.sources_written, path);
        } else if path.starts_with("wiki/") {
            push_unique(&mut self.wiki_pages_written, path);
        }
    }
}

fn push_unique(list: &mut Vec<String>, item: &str) {
    let item = item.trim();
    if !item.is_empty() && !list.iter().any(|existing| existing == item) {
        list.push(item.to_owned());
    }
}

/// Text of the assistant message that carries `tool_call_id`.
pub(crate) fn invocation_assistant_text<'a>(
    session: &'a SessionSnapshot,
    tool_call_id: &str,
) -> Option<&'a str> {
    session
        .recent_messages
        .iter()
        .find(|m| {
            m.role == MessageRole::Assistant
                && !m.text.trim().is_empty()
                && m.tool_calls.iter().any(|tc| tc.call_id == tool_call_id)
        })
        .map(|m| m.text.as_str())
}

/// Closing assistant message of the latest completed run of the session.
pub(crate) fn final_assistant_text(session: &SessionSnapshot) -> Option<&str> {
    let run = session.latest_run.as_ref()?;
    if run.status != RunStatus::Completed {
        return None;
    }
    session
        .recent_messages
        .iter()
        .rev()
        .find(|m| {
            m.role == MessageRole::Assistant
                && m.tool_calls.is_empty()
                && !m.text.trim().is_empty()
                && m.run_id.as_deref() == Some(run.run_id.as_str())
        })
        .map(|m| m.text.as_str())
}
