//! Memory builtins. Fact text lives in the arguments and results, so neither is ever logged
//! (ADR 0024): the lines here carry the tool, the call, the session and a result code.

use super::*;

use crate::{
    services::memory::{FactId, MemoryActor, MemoryChange, MemoryContext, RecallQuery},
    session::SessionMemory,
    tools::builtin::{
        BuiltinToolError, MAX_MEMORY_RECALL_LIMIT, MEMORY_CORRECT_TOOL_NAME,
        MEMORY_FORGET_TOOL_NAME, MEMORY_RECALL_TOOL_NAME, MEMORY_REMEMBER_TOOL_NAME,
        is_memory_write_tool_name, memory_tool_definitions, parse_memory_correct_args,
        parse_memory_forget_args, parse_memory_recall_args, parse_memory_remember_args,
    },
    tools::round::ToolOutcome,
};
use tokio_util::sync::CancellationToken;
use unicode_normalization::UnicodeNormalization;

const RECALL_BODY_MAX_CHARS: usize = 500;
/// What a successful Forget cannot have done, for the model to say out loud.
const FORGET_LIMITS: [&str; 3] = [
    "still_in_this_turn",
    "still_in_session_history",
    "copies_outside_memory_not_deleted",
];
const CLAIM_PHRASES: [&str; 3] = ["đã nhớ", "đã quên", "đã lưu"];

impl SessionActor {
    pub(in super::super) fn execute_memory_tool(&mut self, call: ToolCall, budget: Duration) {
        let Some(memory) = self.session_memory.clone() else {
            self.reject_memory_tool(call, "memory_disabled");
            return;
        };
        let turn = self.turn.as_ref();
        let turn_id = turn.map(|turn| turn.turn_id);
        let cancellation = turn.map(|turn| turn.cancellation.clone());
        if let Some(turn_id) = turn_id {
            self.memory_call_turn = Some(turn_id);
            tracing::info!(
                subsystem = "voice.llm",
                event = "voice_memory_tool_called",
                session_id = %self.session_id,
                turn_id = turn_id.get(),
                tool = %call.name,
                call_id = %call.id,
                "Memory tool called"
            );
        }
        let max_chars = self.max_tool_result_chars;
        let session_id = self.session_id.clone();
        let dispatched = call.clone();
        let call_turn_id = turn_id;
        let work = async move {
            let _cancelled = MemoryCancellationLog {
                cancellation,
                session_id: session_id.clone(),
                turn_id: call_turn_id,
                tool: dispatched.name.clone(),
                call_id: dispatched.id.clone(),
            };
            let started = std::time::Instant::now();
            // `apply` runs in its own task, so dropping this future only ends the wait for its receipt.
            let outcome = run_memory_tool(&memory, &dispatched).await;
            let (recalled_items, recalled_hidden) = recall_counts(&outcome);
            tracing::info!(
                subsystem = "voice.llm",
                event = "voice_memory_tool_completed",
                session_id = %session_id,
                turn_id = call_turn_id.map(TurnId::get),
                tool = %dispatched.name,
                call_id = %dispatched.id,
                code = outcome.as_ref().err().copied().unwrap_or("ok"),
                recalled_items,
                recalled_hidden,
                duration_ms = started.elapsed().as_millis() as u64,
                "Memory tool completed"
            );
            match outcome {
                Ok(value) => ToolOutcome::from_server_json(value, max_chars),
                Err(code) => ToolOutcome::failed(code),
            }
        };
        self.spawn_tool_call(
            call,
            AsyncCallSpec {
                budget,
                source: ToolSource::Builtin(crate::tools::builtin::BuiltinTool::Memory),
                unavailable: "memory_unavailable",
                timed_out: "memory_outcome_unknown",
            },
            work,
        );
    }

    fn reject_memory_tool(&mut self, call: ToolCall, code: &'static str) {
        tracing::warn!(
            subsystem = "voice.llm",
            event = "voice_memory_tool_rejected",
            session_id = %self.session_id,
            tool = %call.name,
            call_id = %call.id,
            code,
            "Memory tool rejected"
        );
        self.complete_tool_call(call, crate::tools::round::ToolOutcome::failed(code));
    }

    /// Only a write's success is a Memory Receipt; a recall proves nothing was saved.
    pub(in super::super) fn note_memory_receipt(&mut self, tool: &str, turn_id: TurnId) {
        if is_memory_write_tool_name(tool) {
            self.memory_receipt_turn = Some(turn_id);
        }
    }

    /// What this turn's model request holds of Memory: row counts only, never the rows.
    pub(in super::super) fn observe_memory_context(
        &self,
        turn_id: TurnId,
        context: &MemoryContext,
        system: &str,
    ) {
        let Some(memory) = &self.session_memory else {
            return;
        };
        tracing::info!(
            subsystem = "voice.llm",
            event = "voice_memory_context_composed",
            session_id = %self.session_id,
            turn_id = turn_id.get(),
            device_db_id = memory.device_db_id,
            mode = ?memory.mode,
            summary_rows = context.rows.len(),
            summary_hidden = context.hidden,
            in_prompt = system.contains("<memory_info>"),
            tools_offered = memory_tool_definitions(memory.mode).len(),
            llm_supports_tools = self.llm_runtime.supports_tools(),
            "Memory context composed for the turn"
        );
    }

    /// Whether the model used Memory for its final answer, and promises it did not keep. It adds
    /// nothing to what the user hears.
    pub(in super::super) fn observe_memory_claim(&self) {
        let Some(turn_id) = self.current_turn_id() else {
            return;
        };
        if self.session_memory.is_none() {
            return;
        }
        let has_receipt = self.memory_receipt_turn == Some(turn_id);
        tracing::info!(
            subsystem = "voice.llm",
            event = "voice_memory_turn_answered",
            session_id = %self.session_id,
            turn_id = turn_id.get(),
            memory_tool_called = self.memory_call_turn == Some(turn_id),
            has_receipt,
            "Turn answered with Memory available"
        );
        if !has_receipt && claims_a_memory_write(&self.generated_response) {
            tracing::warn!(
                subsystem = "voice.llm",
                event = "memory_claim_without_receipt",
                session_id = %self.session_id,
                turn_id = turn_id.get(),
                "Answer claims a Memory write without a receipt"
            );
        }
    }
}

struct MemoryCancellationLog {
    cancellation: Option<CancellationToken>,
    session_id: String,
    turn_id: Option<TurnId>,
    tool: String,
    call_id: String,
}

impl Drop for MemoryCancellationLog {
    fn drop(&mut self) {
        if self
            .cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        {
            tracing::info!(
                subsystem = "voice.llm",
                event = "voice_memory_tool_cancelled",
                session_id = %self.session_id,
                turn_id = self.turn_id.map(TurnId::get),
                tool = %self.tool,
                call_id = %self.call_id,
                "Memory tool cancelled with its turn"
            );
        }
    }
}

/// A recall's item counts, for its log line. A write or a failure has none.
fn recall_counts(outcome: &Result<serde_json::Value, &'static str>) -> (Option<u64>, Option<u64>) {
    let Ok(result) = outcome else {
        return (None, None);
    };
    let items = result
        .get("items")
        .and_then(serde_json::Value::as_array)
        .map(|items| items.len() as u64);
    (
        items,
        result.get("hidden").and_then(serde_json::Value::as_u64),
    )
}

fn claims_a_memory_write(answer: &str) -> bool {
    let answer: String = answer.nfc().flat_map(char::to_lowercase).collect();
    CLAIM_PHRASES.iter().any(|phrase| answer.contains(phrase))
}

/// One arm per Memory builtin. The error is the tool result's code.
async fn run_memory_tool(
    memory: &SessionMemory,
    call: &ToolCall,
) -> Result<serde_json::Value, &'static str> {
    let actor = MemoryActor::VoiceUser {
        device_db_id: memory.device_db_id,
        mode: memory.mode,
    };
    match call.name.as_str() {
        MEMORY_RECALL_TOOL_NAME => recall(memory, &call.arguments).await,
        MEMORY_REMEMBER_TOOL_NAME => remember(memory, actor, &call.arguments).await,
        MEMORY_CORRECT_TOOL_NAME => correct(memory, actor, &call.arguments).await,
        MEMORY_FORGET_TOOL_NAME => forget(memory, actor, &call.arguments).await,
        _ => Err("memory_tool_unknown"),
    }
}

fn invalid_arguments(_: BuiltinToolError) -> &'static str {
    "invalid_arguments"
}

/// An id that is not a fact id, such as a Wiki Page's, names no fact.
fn fact_id(id: &str) -> Result<FactId, &'static str> {
    FactId::parse(id).ok_or("memory_not_found")
}

/// Permissions and every limit are `apply`'s to enforce.
async fn write(
    memory: &SessionMemory,
    actor: MemoryActor,
    change: MemoryChange,
) -> Result<serde_json::Value, &'static str> {
    let receipt = memory
        .core
        .apply(&memory.scope, actor, change)
        .await
        .map_err(|error| error.code())?;
    Ok(serde_json::json!({"ok": true, "receipt": receipt}))
}

async fn remember(
    memory: &SessionMemory,
    actor: MemoryActor,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, &'static str> {
    let args = parse_memory_remember_args(arguments).map_err(invalid_arguments)?;
    let change = MemoryChange::Remember {
        title: args.title,
        hook: args.hook,
        body: args.body,
        kind: args.kind,
        source_ref: None,
    };
    write(memory, actor, change).await
}

async fn correct(
    memory: &SessionMemory,
    actor: MemoryActor,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, &'static str> {
    let args = parse_memory_correct_args(arguments).map_err(invalid_arguments)?;
    let change = MemoryChange::Correct {
        id: fact_id(&args.id)?,
        expected_revision: args.revision,
        title: args.title,
        hook: args.hook,
        body: args.body,
    };
    write(memory, actor, change).await
}

async fn forget(
    memory: &SessionMemory,
    actor: MemoryActor,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, &'static str> {
    let args = parse_memory_forget_args(arguments).map_err(invalid_arguments)?;
    let change = MemoryChange::Forget {
        id: fact_id(&args.id)?,
        expected_revision: args.revision,
    };
    let mut result = write(memory, actor, change).await?;
    result["limits"] = serde_json::json!(FORGET_LIMITS);
    Ok(result)
}

async fn recall(
    memory: &SessionMemory,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, &'static str> {
    let args = parse_memory_recall_args(arguments).map_err(|_| "invalid_arguments")?;
    let limit = args
        .limit
        .unwrap_or(MAX_MEMORY_RECALL_LIMIT)
        .min(MAX_MEMORY_RECALL_LIMIT);
    let found = memory
        .core
        .recall(
            &memory.scope,
            RecallQuery {
                text: args.query,
                limit,
            },
        )
        .await
        .map_err(|error| error.code())?;
    let items: Vec<serde_json::Value> = found
        .items
        .iter()
        .map(|fact| {
            let body: String = fact.body.chars().take(RECALL_BODY_MAX_CHARS).collect();
            serde_json::json!({
                "id": fact.id,
                "revision": fact.revision,
                "title": fact.title,
                "hook": fact.hook,
                "body": body,
                "kind": fact.kind,
                "updated_at": fact.updated_at.to_rfc3339(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "untrusted_data": true,
        "items": items,
        "hidden": found.hidden,
    }))
}
