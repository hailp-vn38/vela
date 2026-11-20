//! Shared host seam for server-owned MCP tools.
//!
//! Each host names its own caller context (`ServerToolHost::Context`), so a System caller can
//! never reach Knowledge, or the reverse, by construction. A Voice Session stores the host and its
//! frozen admission context behind one object-safe `HostRoute`.

use crate::{
    providers::llm::ToolDefinition,
    tools::{
        knowledge_mcp::{KnowledgeMcpAccess, KnowledgeToolContext},
        outcome::{ToolFailure, ToolSource},
        system_mcp::SystemToolContext,
    },
};
use async_trait::async_trait;
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Caller context a host receives. Cancellation and deadline are bound per dispatch; everything
/// else (caller identity, grants, revocation) is frozen at admission or authentication.
pub(crate) trait HostCallContext: Clone + Send + Sync + 'static {
    fn set_cancellation(&mut self, cancellation: CancellationToken);
    fn set_deadline(&mut self, deadline: Instant);

    /// Admission-scoped revocation that should close the owning connection, if the caller has one.
    fn revocation(&self) -> Option<Arc<CancellationToken>> {
        None
    }
}

impl HostCallContext for SystemToolContext {
    fn set_cancellation(&mut self, cancellation: CancellationToken) {
        self.cancellation = cancellation;
    }

    fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }

    fn revocation(&self) -> Option<Arc<CancellationToken>> {
        Some(Arc::clone(&self.revoked))
    }
}

impl HostCallContext for KnowledgeToolContext {
    fn set_cancellation(&mut self, cancellation: CancellationToken) {
        self.cancellation = cancellation;
    }

    fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }
}

#[async_trait]
pub(crate) trait ServerToolHost: Send + Sync + 'static {
    type Context: HostCallContext;

    fn list_tools(&self, context: &Self::Context) -> Vec<ToolDefinition>;

    async fn call_tool(
        &self,
        context: &Self::Context,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure>;
}

/// Object-safe pairing of one host with the context it was admitted under.
#[async_trait]
trait AdmittedHost: Send + Sync {
    fn definitions(&self) -> Vec<ToolDefinition>;

    fn revocation(&self) -> Option<Arc<CancellationToken>>;

    async fn call(
        &self,
        cancellation: CancellationToken,
        deadline: Instant,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure>;
}

struct Admitted<H: ServerToolHost> {
    host: Arc<H>,
    context: H::Context,
}

#[async_trait]
impl<H: ServerToolHost> AdmittedHost for Admitted<H> {
    fn definitions(&self) -> Vec<ToolDefinition> {
        self.host.list_tools(&self.context)
    }

    fn revocation(&self) -> Option<Arc<CancellationToken>> {
        self.context.revocation()
    }

    async fn call(
        &self,
        cancellation: CancellationToken,
        deadline: Instant,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure> {
        let mut context = self.context.clone();
        context.set_cancellation(cancellation);
        context.set_deadline(deadline);
        self.host.call_tool(&context, name, arguments).await
    }
}

/// One admitted host plus its frozen admission context and Voice Session execution policy.
#[derive(Clone)]
pub(crate) struct HostRoute {
    admitted: Arc<dyn AdmittedHost>,
    pub source: ToolSource,
    pub max_result_chars: usize,
    pub budget_cap: Option<Duration>,
    pub requires_llm_continuation: bool,
}

impl HostRoute {
    pub(crate) fn new<H: ServerToolHost>(
        host: Arc<H>,
        context: H::Context,
        source: ToolSource,
        max_result_chars: usize,
        budget_cap: Option<Duration>,
        requires_llm_continuation: bool,
    ) -> Self {
        Self {
            admitted: Arc::new(Admitted { host, context }),
            source,
            max_result_chars,
            budget_cap,
            requires_llm_continuation,
        }
    }

    pub(crate) fn system(
        host: Arc<crate::tools::system_mcp::SystemMcp>,
        context: SystemToolContext,
        max_result_chars: usize,
    ) -> Self {
        Self::new(
            host,
            context,
            ToolSource::System,
            max_result_chars,
            None,
            false,
        )
    }

    pub(crate) fn knowledge_voice(
        host: Arc<crate::tools::knowledge_mcp::voice_view::KnowledgeVoiceView>,
        max_result_chars: usize,
    ) -> Self {
        let budget = crate::tools::knowledge_mcp::voice_view::WIKI_CALL_BUDGET;
        let context = KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadOnly,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + budget,
        };
        Self::new(
            host,
            context,
            ToolSource::Knowledge,
            max_result_chars,
            Some(budget),
            true,
        )
    }

    pub(crate) fn definitions(&self) -> Vec<ToolDefinition> {
        self.admitted.definitions()
    }

    pub(crate) fn revocation(&self) -> Option<Arc<CancellationToken>> {
        self.admitted.revocation()
    }

    /// Runs one call with this dispatch's cancellation and deadline bound into the frozen context.
    pub(crate) async fn call(
        &self,
        cancellation: CancellationToken,
        deadline: Instant,
        name: &str,
        arguments: Value,
    ) -> Result<Value, ToolFailure> {
        self.admitted
            .call(cancellation, deadline, name, arguments)
            .await
    }
}
