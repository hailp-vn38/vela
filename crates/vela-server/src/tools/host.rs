//! Shared host seam for server-owned MCP tools.

use crate::{
    providers::llm::ToolDefinition,
    tools::{
        knowledge_mcp::{KnowledgeMcpAccess, KnowledgeToolContext},
        outcome::{ToolFailure, ToolSource},
        system_mcp::{SystemCaller, SystemToolContext, SystemToolGrants},
    },
};
use async_trait::async_trait;
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(crate) enum HostCaller {
    System(SystemCaller),
    Knowledge,
}

#[derive(Clone, Copy)]
pub(crate) enum HostAccess {
    System(SystemToolGrants),
    Knowledge(KnowledgeMcpAccess),
}

/// Caller authority and per-dispatch cancellation/deadline shared by server tool hosts.
#[derive(Clone)]
pub(crate) struct HostContext {
    pub caller: HostCaller,
    pub access: HostAccess,
    pub revoked: Arc<CancellationToken>,
    pub cancellation: CancellationToken,
    pub deadline: Instant,
}

impl HostContext {
    pub(crate) fn from_system(context: SystemToolContext) -> Self {
        Self {
            caller: HostCaller::System(context.caller),
            access: HostAccess::System(context.grants),
            revoked: context.revoked,
            cancellation: context.cancellation,
            deadline: context.deadline,
        }
    }

    pub(crate) fn system_context(&self) -> Option<SystemToolContext> {
        let HostCaller::System(caller) = &self.caller else {
            return None;
        };
        let HostAccess::System(grants) = self.access else {
            return None;
        };
        Some(SystemToolContext {
            caller: caller.clone(),
            grants,
            revoked: Arc::clone(&self.revoked),
            cancellation: self.cancellation.clone(),
            deadline: self.deadline,
        })
    }

    pub(crate) fn from_knowledge(context: KnowledgeToolContext) -> Self {
        Self {
            caller: HostCaller::Knowledge,
            access: HostAccess::Knowledge(context.access),
            revoked: Arc::new(CancellationToken::new()),
            cancellation: context.cancellation,
            deadline: context.deadline,
        }
    }

    pub(crate) fn knowledge_context(&self) -> Option<KnowledgeToolContext> {
        let HostCaller::Knowledge = &self.caller else {
            return None;
        };
        let HostAccess::Knowledge(access) = self.access else {
            return None;
        };
        Some(KnowledgeToolContext {
            access,
            cancellation: self.cancellation.clone(),
            deadline: self.deadline,
        })
    }

    pub(crate) fn for_knowledge_voice() -> Self {
        Self::from_knowledge(KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadOnly,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + Duration::from_secs(5),
        })
    }
}

#[async_trait]
pub(crate) trait ServerToolHost: Send + Sync {
    fn list_tools(&self, context: &HostContext) -> Vec<ToolDefinition>;

    async fn call_tool(
        &self,
        context: &HostContext,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure>;
}

/// One admitted host plus its frozen admission context and Voice Session execution policy.
#[derive(Clone)]
pub(crate) struct HostRoute {
    pub host: Arc<dyn ServerToolHost>,
    pub context: HostContext,
    pub source: ToolSource,
    pub max_result_chars: usize,
    pub budget_cap: Option<Duration>,
    pub requires_llm_continuation: bool,
}

impl HostRoute {
    pub(crate) fn system(
        host: Arc<crate::tools::system_mcp::SystemMcp>,
        context: SystemToolContext,
        max_result_chars: usize,
    ) -> Self {
        Self {
            host,
            context: HostContext::from_system(context),
            source: ToolSource::System,
            max_result_chars,
            budget_cap: None,
            requires_llm_continuation: false,
        }
    }

    pub(crate) fn knowledge_voice(
        host: Arc<crate::tools::knowledge_mcp::voice_view::KnowledgeVoiceView>,
        max_result_chars: usize,
    ) -> Self {
        Self {
            host,
            context: HostContext::for_knowledge_voice(),
            source: ToolSource::Knowledge,
            max_result_chars,
            budget_cap: Some(Duration::from_secs(5)),
            requires_llm_continuation: true,
        }
    }

    pub(crate) fn definitions(&self) -> Vec<ToolDefinition> {
        self.host.list_tools(&self.context)
    }
}
