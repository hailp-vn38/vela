//! Recipes made of tool steps only.
use super::recipes_agent::{metadata, outline, progress};
use super::tools::VIDEO_IDS;
use orchestrator::{
    ModelMessage, ModelRole, ModelToolCall, RecipeDecision, RecipeMetadata, RecipeProgress,
    RecipeStepKind, RecipeValidationError, TaskRecipe,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn call(id: &str, name: &str, arguments: Value) -> ModelToolCall {
    ModelToolCall {
        id: id.into(),
        name: name.into(),
        arguments,
        signature: None,
    }
}

fn tool_result_of(transcript: &[ModelMessage], tool: &str) -> Option<usize> {
    transcript
        .iter()
        .rposition(|m| m.role == ModelRole::Tool && m.tool_name.as_deref() == Some(tool))
}

/// Fetches a playlist two videos per batch, asking the ledger for the next batch each time.
pub struct CompactionPlaylistRecipe {
    /// Set once the recipe has seen a compaction summary in its transcript.
    pub saw_summary: Arc<AtomicBool>,
}

impl TaskRecipe for CompactionPlaylistRecipe {
    fn metadata(&self) -> RecipeMetadata {
        metadata(
            "compaction_playlist",
            "Collects a playlist in ledger-backed batches.",
            vec![outline(
                "Fetch transcripts",
                RecipeStepKind::Tool,
                &["collection_status", "yt_fetch_transcript"],
                &[],
            )],
            16,
        )
    }

    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        Ok(params.clone())
    }

    fn next(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeDecision {
        if transcript
            .iter()
            .any(|m| m.text.contains("<conversation_summary>"))
        {
            self.saw_summary.store(true, Ordering::SeqCst);
        }
        let status = tool_result_of(transcript, "collection_status");
        let fetch = tool_result_of(transcript, "yt_fetch_transcript");
        let Some(status_at) = status.filter(|s| fetch.is_none_or(|f| f < *s)) else {
            return RecipeDecision::ToolCalls(vec![call(
                &format!("status-{}", transcript.len()),
                "collection_status",
                json!({}),
            )]);
        };
        let next: Vec<&str> = transcript[status_at]
            .text
            .split("NEXT:")
            .nth(1)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split("video_id=").nth(1)?.split_whitespace().next())
            .take(2)
            .collect();
        if next.is_empty() {
            return RecipeDecision::Complete(format!(
                "Fetched {} playlist transcripts.",
                VIDEO_IDS.len()
            ));
        }
        RecipeDecision::ToolCalls(
            next.into_iter()
                .enumerate()
                .map(|(i, id)| {
                    call(
                        &format!("fetch-{id}-{}-{i}", transcript.len()),
                        "yt_fetch_transcript",
                        json!({"video_id": id}),
                    )
                })
                .collect(),
        )
    }

    fn progress(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeProgress {
        let remaining = transcript
            .iter()
            .rev()
            .find(|m| {
                m.role == ModelRole::Tool && m.tool_name.as_deref() == Some("collection_status")
            })
            .and_then(|m| m.text.split("REMAINING: ").nth(1))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse::<usize>().ok());
        RecipeProgress {
            current_step: remaining.filter(|r| *r > 0).map(|_| 0),
            completed_steps: if remaining == Some(0) {
                vec![0]
            } else {
                vec![]
            },
            summary: remaining.map(|r| format!("{r} of {} transcripts remain", VIDEO_IDS.len())),
            ..progress(None)
        }
    }
}

/// Calls its tools once, then completes with `answer`.
pub struct ToolsOnceRecipe {
    pub id: &'static str,
    pub tools: &'static [&'static str],
    pub answer: &'static str,
    pub max_steps: u32,
}

impl TaskRecipe for ToolsOnceRecipe {
    fn metadata(&self) -> RecipeMetadata {
        metadata(
            self.id,
            "One batch of tool calls.",
            vec![outline("Run tools", RecipeStepKind::Tool, self.tools, &[])],
            self.max_steps,
        )
    }

    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError> {
        Ok(params.clone())
    }

    fn next(&self, _params: &Value, transcript: &[ModelMessage]) -> RecipeDecision {
        if transcript
            .iter()
            .any(|m| m.role == ModelRole::Tool && !m.text.starts_with("error "))
        {
            return RecipeDecision::Complete(self.answer.into());
        }
        RecipeDecision::ToolCalls(
            self.tools
                .iter()
                .map(|t| call(&format!("call_{t}"), t, json!({})))
                .collect(),
        )
    }

    fn progress(&self, _params: &Value, _transcript: &[ModelMessage]) -> RecipeProgress {
        progress(Some(0))
    }
}
