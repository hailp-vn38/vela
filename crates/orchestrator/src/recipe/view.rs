//! `TaskRecipeView`: the recipe's own progress, corrected by how the Task actually ended.
use super::{RecipeDecision, TaskRecipe, TaskRecipeView};
use crate::task::{Task, TaskStatus};
use crate::{MessageRole, MessageView, ModelMessage, ModelRole, ModelToolCall};
use serde_json::Value;

/// Messages of a session as the model saw them, for replaying a recipe's pure functions.
pub(crate) fn model_transcript(messages: &[MessageView]) -> Vec<ModelMessage> {
    let tool_names: std::collections::HashMap<&str, &str> = messages
        .iter()
        .flat_map(|m| m.tool_calls.iter())
        .map(|call| (call.call_id.as_str(), call.name.as_str()))
        .collect();
    messages
        .iter()
        .map(|message| ModelMessage {
            role: match message.role {
                MessageRole::User => ModelRole::User,
                MessageRole::Assistant => ModelRole::Assistant,
                MessageRole::Tool => ModelRole::Tool,
            },
            text: message.text.clone(),
            tool_calls: message
                .tool_calls
                .iter()
                .map(|call| ModelToolCall {
                    id: call.call_id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                    signature: None,
                })
                .collect(),
            tool_call_id: message.tool_call_id.clone(),
            tool_name: message
                .tool_call_id
                .as_deref()
                .and_then(|id| tool_names.get(id).copied())
                .map(str::to_owned),
        })
        .collect()
}

/// `root_run_error` is the error of the recipe root's latest run, given once the Task has a
/// followup session (the Task row then describes the followup, not the recipe).
pub(crate) fn build_view(
    recipe: &dyn TaskRecipe,
    task: &Task,
    params: Value,
    transcript: &[ModelMessage],
    root_run_error: Option<(String, String)>,
) -> TaskRecipeView {
    let metadata = recipe.metadata();
    let mut progress = recipe.progress(&params, transcript);
    match recipe.next(&params, transcript) {
        RecipeDecision::Complete(_) => finish(&mut progress, metadata.outline.len()),
        RecipeDecision::Failed {
            stop_reason,
            failed_step,
        } => {
            progress.current_step = None;
            progress.stop_reason = Some(stop_reason);
            progress.failed_step = Some(failed_step);
        }
        RecipeDecision::ToolCalls(_) => {}
    }
    let has_followup = task.followup_session_id.is_some();
    if task.status == TaskStatus::Completed && !has_followup {
        finish(&mut progress, metadata.outline.len());
    } else if let Some((code, message)) = root_run_error.filter(|_| has_followup) {
        progress.stop_reason = Some(if message.is_empty() { code } else { message });
        if progress.failed_step.is_none() {
            progress.failed_step = progress.current_step;
        }
        progress.current_step = None;
    } else if !has_followup
        && matches!(
            task.status,
            TaskStatus::Stopped
                | TaskStatus::Failed
                | TaskStatus::Cancelled
                | TaskStatus::Interrupted
        )
        && progress.stop_reason.is_none()
    {
        progress.stop_reason = task
            .error_message
            .clone()
            .or_else(|| task.error_code.clone())
            .or_else(|| task.progress_summary.clone())
            .or_else(|| Some(format!("Task {}", task.status.as_str())));
        progress.failed_step = progress.current_step;
        progress.current_step = None;
    }
    TaskRecipeView {
        id: metadata.id,
        version: metadata.version,
        title: metadata.title,
        params,
        outline: metadata.outline,
        progress,
    }
}

fn finish(progress: &mut super::RecipeProgress, steps: usize) {
    progress.current_step = None;
    progress.completed_steps = (0..steps).collect();
    progress.completed_items = progress.total_items;
    progress.stop_reason = None;
    progress.failed_step = None;
}
