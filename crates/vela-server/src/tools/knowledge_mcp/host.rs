//! Shared MCP host adapter for the Knowledge call path.

use super::{KnowledgeMcp, KnowledgeToolContext, KnowledgeToolError};
use crate::{
    providers::llm::ToolDefinition,
    tools::{
        host::{HostAccess, HostCaller, HostContext, ServerToolHost},
        outcome::{CommonFailure, FailureClass, ToolFailure, ToolSource},
    },
};
use async_trait::async_trait;
use serde_json::Value;

#[async_trait]
impl ServerToolHost for KnowledgeMcp {
    fn list_tools(&self, context: &HostContext) -> Vec<ToolDefinition> {
        if !matches!(&context.caller, HostCaller::Knowledge)
            || !matches!(context.access, HostAccess::Knowledge(_))
        {
            return Vec::new();
        }
        let Some(context) = context.knowledge_context() else {
            return Vec::new();
        };
        KnowledgeMcp::list_tools(self, &context)
    }

    async fn call_tool(
        &self,
        context: &HostContext,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure> {
        let Some(context) = context.knowledge_context() else {
            return Err(ToolFailure::source(
                ToolSource::Knowledge,
                FailureClass::Denied,
            ));
        };
        KnowledgeMcp::call_tool(self, &context, name, arguments)
            .await
            .map_err(knowledge_tool_failure)
    }
}

fn knowledge_tool_failure(error: KnowledgeToolError) -> ToolFailure {
    match error {
        KnowledgeToolError::InvalidArguments(message) => ToolFailure::with_message(
            ToolFailure::common(CommonFailure::InvalidArguments),
            format!("invalid_arguments: {message}"),
        ),
        KnowledgeToolError::ExecutionFailed(message) => ToolFailure::with_message(
            ToolFailure::source(ToolSource::Knowledge, FailureClass::Error),
            format!("knowledge_tool_error: {message}"),
        ),
        error => error
            .tool_failure()
            .expect("all non-message Knowledge errors have a canonical failure"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::knowledge_mcp::KnowledgeMcpAccess;
    use llm_wiki::WikiEngine;
    use std::sync::Arc;
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

    fn context(access: KnowledgeMcpAccess) -> HostContext {
        HostContext::from_knowledge(KnowledgeToolContext {
            access,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + std::time::Duration::from_secs(5),
        })
    }

    #[tokio::test]
    async fn host_errors_keep_canonical_codes_and_knowledge_details() {
        let root = std::env::temp_dir().join(format!("knowledge-host-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let engine = Arc::new(WikiEngine::open(&root).unwrap());
        let knowledge = KnowledgeMcp::new(engine, None, true, 12_000);
        let context = context(KnowledgeMcpAccess::ReadWrite);

        let invalid = ServerToolHost::call_tool(
            &knowledge,
            &context,
            "wiki_write_file",
            serde_json::json!({"scope":"wiki"}),
        )
        .await
        .unwrap_err();
        assert_eq!(invalid.code(), "invalid_arguments");
        assert!(invalid.message().starts_with("invalid_arguments: "));

        let failed = ServerToolHost::call_tool(
            &knowledge,
            &context,
            "wiki_get",
            serde_json::json!({"file":"wiki/missing.md"}),
        )
        .await
        .unwrap_err();
        assert_eq!(failed.code(), "knowledge_tool_error");
        assert!(failed.message().starts_with("knowledge_tool_error: "));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn knowledge_host_requires_knowledge_authority() {
        let root = std::env::temp_dir().join(format!("knowledge-host-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let engine = Arc::new(WikiEngine::open(&root).unwrap());
        let knowledge = KnowledgeMcp::new(engine, None, true, 12_000);
        let no_authority = HostContext::from_system(crate::tools::system_mcp::SystemToolContext {
            caller: crate::tools::system_mcp::SystemCaller::Remote {
                subject: "test".into(),
                jti: "test".into(),
                expires_at: 0,
            },
            grants: crate::tools::system_mcp::SystemToolGrants::default(),
            revoked: Arc::new(CancellationToken::new()),
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + std::time::Duration::from_secs(5),
        });

        assert!(ServerToolHost::list_tools(&knowledge, &no_authority).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}
