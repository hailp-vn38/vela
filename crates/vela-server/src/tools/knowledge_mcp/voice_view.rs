//! Read-only view of Knowledge MCP tools exposed to a Voice Session.

use super::{KnowledgeMcp, KnowledgeMcpAccess, KnowledgeToolContext};
use crate::{
    providers::llm::ToolDefinition,
    tools::{
        builtin::{
            MAX_WIKI_SEARCH_LIMIT, WIKI_READ_TOOL_NAME, WIKI_SEARCH_TOOL_NAME,
            parse_wiki_read_args, parse_wiki_search_args, wiki_tool_definitions,
        },
        host::ServerToolHost,
        outcome::{CommonFailure, FailureClass, ToolFailure, ToolSource},
    },
};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) const WIKI_CALL_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);
const WIKI_RESULT_MAX_CHARS: usize = 6_000;
const WIKI_READ_MAX_LINES: usize = 80;

pub(crate) struct KnowledgeVoiceView {
    knowledge: Arc<KnowledgeMcp>,
}

impl KnowledgeVoiceView {
    pub(crate) fn new(knowledge: Arc<KnowledgeMcp>) -> Self {
        Self { knowledge }
    }
}

#[async_trait]
impl ServerToolHost for KnowledgeVoiceView {
    type Context = KnowledgeToolContext;

    fn list_tools(&self, _context: &KnowledgeToolContext) -> Vec<ToolDefinition> {
        wiki_tool_definitions()
    }

    async fn call_tool(
        &self,
        context: &KnowledgeToolContext,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure> {
        let mut knowledge_context = context.clone();
        knowledge_context.access = KnowledgeMcpAccess::ReadOnly;
        knowledge_context.deadline = knowledge_context
            .deadline
            .min(tokio::time::Instant::now() + WIKI_CALL_BUDGET);

        self.run_tool(&knowledge_context, name, arguments).await
    }
}

impl KnowledgeVoiceView {
    async fn run_tool(
        &self,
        context: &KnowledgeToolContext,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure> {
        let (tool, arguments) = match name {
            WIKI_SEARCH_TOOL_NAME => {
                let args = parse_wiki_search_args(&arguments)
                    .map_err(|_| ToolFailure::common(CommonFailure::InvalidArguments))?;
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
                let args = parse_wiki_read_args(&arguments)
                    .map_err(|_| ToolFailure::common(CommonFailure::InvalidArguments))?;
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
            _ => {
                return Err(ToolFailure::source(
                    ToolSource::Knowledge,
                    FailureClass::Denied,
                ));
            }
        };

        let found = ServerToolHost::call_tool(self.knowledge.as_ref(), context, tool, arguments)
            .await
            .map_err(|failure| failure.without_message())?;
        let mut result = super::bound_result_chars(found, WIKI_RESULT_MAX_CHARS);
        result["untrusted_data"] = json!(true);
        Ok(result)
    }
}

#[cfg(test)]
#[path = "voice_view_tests.rs"]
mod tests;
