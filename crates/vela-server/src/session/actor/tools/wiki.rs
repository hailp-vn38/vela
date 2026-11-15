//! Read-only Wiki builtins. Queries and page text live in the arguments and results, so neither is
//! ever logged: the lines here carry the tool, the call, the session and a result code.

use super::*;

use crate::tools::{
    builtin::{
        MAX_WIKI_SEARCH_LIMIT, WIKI_READ_TOOL_NAME, WIKI_SEARCH_TOOL_NAME, parse_wiki_read_args,
        parse_wiki_search_args,
    },
    knowledge_mcp::{
        KnowledgeMcp, KnowledgeMcpAccess, KnowledgeToolContext, KnowledgeToolError,
        bound_result_chars,
    },
    round::ToolOutcome,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// A lookup the user is waiting on out loud; anything slower belongs in a Task.
const WIKI_CALL_BUDGET: Duration = Duration::from_secs(5);
const WIKI_RESULT_MAX_CHARS: usize = 6_000;
const WIKI_READ_MAX_LINES: usize = 80;

impl SessionActor {
    pub(in super::super) fn execute_wiki_tool(&mut self, call: ToolCall, budget: Duration) {
        let Some(wiki) = self.session_wiki.clone() else {
            self.reject_wiki_tool(call, "wiki_disabled");
            return;
        };
        let turn_id = self.current_turn_id();
        if let Some(turn_id) = turn_id {
            tracing::info!(
                event = "voice_wiki_tool_called",
                session_id = %self.session_id,
                turn_id = turn_id.get(),
                tool = %call.name,
                call_id = %call.id,
            );
        }
        let bounded_budget = budget.min(WIKI_CALL_BUDGET);
        let context = KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadOnly,
            cancellation: self
                .turn
                .as_ref()
                .map(|turn| turn.cancellation.clone())
                .unwrap_or_default(),
            deadline: tokio::time::Instant::now() + bounded_budget,
        };
        let max_chars = self.max_tool_result_chars;
        let session_id = self.session_id.clone();
        let dispatched = call.clone();
        let work = async move {
            let outcome = run_wiki_tool(&wiki, &context, &dispatched).await;
            tracing::info!(
                event = "voice_wiki_tool_completed",
                session_id = %session_id,
                tool = %dispatched.name,
                call_id = %dispatched.id,
                code = outcome.as_ref().err().copied().unwrap_or("ok"),
            );
            match outcome {
                Ok(value) => ToolOutcome::from_server_json(value, max_chars),
                Err(code) => ToolOutcome::failed(code),
            }
        };
        self.spawn_tool_call(
            call,
            AsyncCallSpec {
                budget: bounded_budget,
                source: ToolSource::Builtin(crate::tools::builtin::BuiltinTool::Wiki),
                unavailable: "wiki_unavailable",
                timed_out: "wiki_timeout",
            },
            work,
        );
    }

    fn reject_wiki_tool(&mut self, call: ToolCall, code: &'static str) {
        tracing::warn!(
            event = "voice_wiki_tool_rejected",
            session_id = %self.session_id,
            tool = %call.name,
            call_id = %call.id,
            code,
        );
        self.complete_tool_call(call, crate::tools::round::ToolOutcome::failed(code));
    }
}

/// Lexical search needs no embedder and no reranker, which keeps a spoken lookup fast. The error
/// is the tool result's code; engine messages can hold vault paths, so they stay out of it.
async fn run_wiki_tool(
    wiki: &Arc<KnowledgeMcp>,
    context: &KnowledgeToolContext,
    call: &ToolCall,
) -> Result<Value, &'static str> {
    let (tool, arguments) = match call.name.as_str() {
        WIKI_SEARCH_TOOL_NAME => {
            let args = parse_wiki_search_args(&call.arguments).map_err(|_| "invalid_arguments")?;
            let limit = args
                .limit
                .unwrap_or(MAX_WIKI_SEARCH_LIMIT)
                .min(MAX_WIKI_SEARCH_LIMIT);
            (
                "wiki_query",
                json!({
                    "searches": [{"type": "lex", "query": args.query}],
                    "collections": ["wiki"],
                    "limit": limit,
                    "rerank": false,
                }),
            )
        }
        WIKI_READ_TOOL_NAME => {
            let args = parse_wiki_read_args(&call.arguments).map_err(|_| "invalid_arguments")?;
            (
                "wiki_get",
                json!({
                    "file": args.file,
                    "from_line": args.from_line,
                    "max_lines": WIKI_READ_MAX_LINES,
                    "line_numbers": false,
                }),
            )
        }
        _ => return Err("wiki_tool_unknown"),
    };
    let found = wiki
        .call_tool(context, tool, arguments)
        .await
        .map_err(error_code)?;
    let mut result = bound_result_chars(found, WIKI_RESULT_MAX_CHARS);
    result["untrusted_data"] = json!(true);
    Ok(result)
}

fn error_code(error: KnowledgeToolError) -> &'static str {
    match error {
        KnowledgeToolError::Denied => "wiki_tool_denied",
        KnowledgeToolError::InvalidArguments(_) => "invalid_arguments",
        KnowledgeToolError::ExecutionFailed(_) => "wiki_lookup_failed",
        KnowledgeToolError::Unavailable => "wiki_unavailable",
        KnowledgeToolError::Cancelled => "wiki_cancelled",
        KnowledgeToolError::Timeout => "wiki_timeout",
        KnowledgeToolError::ReadOnly => "wiki_read_only",
    }
}
