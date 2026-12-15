//! The provider for `gateway:<model ref>`. A Muse model is served by `MuseProvider`; every other
//! vendor goes through the `llm_gateway` facade, which reads the model's catalog row on each call.
//! Both paths refuse a model the catalog does not serve before any upstream call (G5).

use std::{sync::Arc, time::Duration};

use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{
        AgentTaskError, AgentTaskProvider, AgentTurnOutput, AgentTurnRequest, DurableMediaProvider,
        LlmCapabilityTag, LlmError, LlmEventStream, LlmOperation, LlmOutput, LlmProvider,
        LlmRequest, OperationJournal, OperationState, capability_tags_support, collect_chat_stream,
        effective_capability_tags,
        muse::{client::MuseVmTransport, provider::MuseProvider},
    },
};
use ::llm_gateway::{
    CallMode, Gateway, GatewayBinding, GatewayCallError, GatewayCallStream, GatewayModels,
    GatewayVendor, ModelRef, wire::new_call_detail_sink,
};

const ADAPTER: &str = "gateway";

/// Read timeout for the HTTP client: the longer of first-byte and idle, plus a 30 s margin.
pub(crate) fn gateway_read_timeout(config: &GatewayModelConfig) -> Duration {
    let limits = config.resolved_limits();
    limits.first_byte.max(limits.idle) + Duration::from_secs(30)
}

enum Backend {
    Muse(Box<MuseProvider>),
    Facade(Gateway),
}

/// One provider type for every `gateway:` ref. It is built once per model ref.
pub struct GatewayLlmProvider {
    model: ModelRef,
    config: GatewayModelConfig,
    tags: Vec<LlmCapabilityTag>,
    backend: Backend,
    /// Reads the model's catalog row before a Muse call. The facade reads it for the other vendors.
    catalog: GatewayModels,
}

impl GatewayLlmProvider {
    /// Builds the provider for `model`. `config` carries the model's limits and tags, and its
    /// binding is `model.binding()`.
    pub fn new(
        model: &ModelRef,
        config: &GatewayModelConfig,
        context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        Self::build(model, config, context, None)
    }

    /// Builds a Muse provider whose connections go through `transport`, so a test can count them.
    #[cfg(test)]
    pub(crate) fn new_with_muse_transport(
        model: &ModelRef,
        config: &GatewayModelConfig,
        context: &ProviderBuildContext,
        transport: Arc<dyn MuseVmTransport>,
    ) -> Result<Self, LlmError> {
        Self::build(model, config, context, Some(transport))
    }

    fn build(
        model: &ModelRef,
        config: &GatewayModelConfig,
        context: &ProviderBuildContext,
        muse_transport: Option<Arc<dyn MuseVmTransport>>,
    ) -> Result<Self, LlmError> {
        if !config.valid() {
            return Err(LlmError::Failed);
        }
        let leases = Arc::clone(&context.gateway);
        let catalog = leases.models();
        let backend = if model.vendor() == GatewayVendor::Muse {
            Backend::Muse(Box::new(MuseProvider::new(
                config,
                leases,
                ADAPTER,
                muse_transport,
                Arc::clone(&context.persist_muse_runtime_credential),
            )?))
        } else {
            let gateway = Gateway::new(leases, gateway_read_timeout(config))?
                .with_endpoint(config.base_url.clone());
            Backend::Facade(gateway)
        };
        Ok(Self {
            model: model.clone(),
            config: config.clone(),
            tags: effective_capability_tags(config.tags.as_deref()),
            backend,
            catalog,
        })
    }

    /// Refuses a model the catalog does not serve (G5). Called before every Muse call.
    async fn ensure_served(&self) -> Result<(), LlmError> {
        self.catalog
            .served(&self.model)
            .await
            .map(|_| ())
            .ok_or(LlmError::Rejected)
    }

    fn muse(&self) -> Option<&MuseProvider> {
        match &self.backend {
            Backend::Muse(provider) => Some(provider),
            Backend::Facade(_) => None,
        }
    }

    /// Opens the upstream stream for the agent route. Errors keep their gateway classification,
    /// which the route maps to an agent error.
    pub(crate) async fn open_chat_stream_call(
        &self,
        request: &LlmRequest,
        mode: CallMode,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        match &self.backend {
            Backend::Muse(provider) => {
                if self.catalog.served(&self.model).await.is_none() {
                    return Err(GatewayCallError {
                        kind: ::llm_gateway::GatewayCallErrorKind::Refused,
                        account_key: None,
                        detail: None,
                    });
                }
                Ok(GatewayCallStream {
                    events: provider
                        .stream(request.clone())
                        .await
                        .map_err(|error| gateway_call_error_from_llm(error, &self.config.binding))?,
                    account_key: None,
                    detail_sink: new_call_detail_sink(),
                })
            }
            Backend::Facade(gateway) => gateway.open_chat(&self.model, request, mode).await,
        }
    }

    async fn open_chat_stream(
        &self,
        request: LlmRequest,
        force_reasoning: bool,
    ) -> Result<LlmEventStream, LlmError> {
        let mode = CallMode {
            strict_completion: false,
            force_reasoning,
            ..CallMode::default()
        };
        self.open_chat_stream_call(&request, mode)
            .await
            .map(|stream| stream.events)
            .map_err(|error| {
                log_gateway_call_error(&error);
                LlmError::from(error)
            })
    }
}

#[async_trait::async_trait]
impl LlmProvider for GatewayLlmProvider {
    fn agent_task(&self) -> Option<&dyn AgentTaskProvider> {
        self.muse().map(|_| self as &dyn AgentTaskProvider)
    }

    fn durable_media(&self) -> Option<&dyn DurableMediaProvider> {
        self.muse().map(|_| self as &dyn DurableMediaProvider)
    }

    fn supports_tools(&self) -> bool {
        match &self.backend {
            Backend::Muse(provider) => provider.supports_tools(),
            Backend::Facade(_) => true,
        }
    }

    fn adapter(&self) -> &'static str {
        ADAPTER
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        &self.tags
    }

    fn supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        !matches!(tag, LlmCapabilityTag::Audio | LlmCapabilityTag::Embedding)
            && capability_tags_support(&self.tags, tag)
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        match &self.backend {
            Backend::Muse(provider) => {
                self.ensure_served().await?;
                provider.stream(request).await
            }
            Backend::Facade(_) => {
                self.ensure_tag(LlmCapabilityTag::Chat)?;
                self.open_chat_stream(request, false).await
            }
        }
    }

    async fn execute_operation(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        let gateway = match &self.backend {
            Backend::Muse(provider) => {
                self.ensure_served().await?;
                return provider.execute_operation(operation).await;
            }
            Backend::Facade(gateway) => gateway,
        };
        match operation {
            LlmOperation::Chat { request, reasoning } => {
                let required = if reasoning {
                    LlmCapabilityTag::Reasoning
                } else {
                    LlmCapabilityTag::Chat
                };
                self.ensure_tag(required)?;
                let stream = self.open_chat_stream(request, reasoning).await?;
                collect_chat_stream(stream).await
            }
            LlmOperation::Vision {
                prompt,
                image_bytes,
                mime_type,
            } => {
                self.ensure_tag(LlmCapabilityTag::Vision)?;
                tokio::time::timeout(
                    self.config.resolved_limits().max_total,
                    gateway.vision_model(&self.model, &prompt, &image_bytes, &mime_type),
                )
                .await
                .map_err(|_| LlmError::Timeout)?
                .map_err(|error| {
                    log_gateway_call_error(&error);
                    LlmError::from(error)
                })
            }
            other => Err(LlmError::UnsupportedCapability(
                other.required_tag().as_str(),
            )),
        }
    }
}

/// The agent task and the durable media of a Muse model are reached through this provider, so
/// each call checks the catalog first. Only a Muse model exposes them (see `agent_task`).
#[async_trait::async_trait]
impl AgentTaskProvider for GatewayLlmProvider {
    async fn run_turn(
        &self,
        request: &AgentTurnRequest,
        journal: &dyn OperationJournal,
        progress: &(dyn for<'a> Fn(&'a str) + Send + Sync),
    ) -> Result<AgentTurnOutput, AgentTaskError> {
        let Some(muse) = self.muse() else {
            return Err(AgentTaskError::Rejected(
                "this model has no agent task".to_owned(),
            ));
        };
        if self.ensure_served().await.is_err() {
            return Err(AgentTaskError::Rejected(
                "the gateway does not serve this model".to_owned(),
            ));
        }
        muse.run_turn(request, journal, progress).await
    }
}

#[async_trait::async_trait]
impl DurableMediaProvider for GatewayLlmProvider {
    async fn submit(
        &self,
        op: &LlmOperation,
        existing: Option<&orchestrator::ToolOperation>,
        io: &dyn OperationJournal,
    ) -> Result<LlmOutput, LlmError> {
        let muse = self.muse().ok_or(LlmError::Rejected)?;
        self.ensure_served().await?;
        muse.submit(op, existing, io).await
    }

    async fn reconcile_submitting(&self, op: &orchestrator::ToolOperation) -> Option<u32> {
        let muse = self.muse()?;
        self.ensure_served().await.ok()?;
        muse.reconcile_submitting(op).await
    }

    async fn resume(
        &self,
        state: &OperationState,
        io: &dyn OperationJournal,
    ) -> Result<LlmOutput, LlmError> {
        let muse = self.muse().ok_or(LlmError::Rejected)?;
        self.ensure_served().await?;
        muse.resume(state, io).await
    }
}

pub(crate) fn log_gateway_call_error(error: &GatewayCallError) {
    if error.detail.is_some() {
        tracing::warn!(
            event = "llm_gateway_call_failed",
            account_key = error.account_key.as_deref().unwrap_or("unknown"),
            detail = error.detail.as_deref().unwrap_or_default(),
            "LLM Gateway call failed"
        );
    }
}

fn gateway_call_error_from_llm(error: LlmError, binding: &GatewayBinding) -> GatewayCallError {
    use ::llm_gateway::{FailureKind, GatewayCallErrorKind};

    let kind = match error {
        LlmError::RateLimited { retry_after_secs } => FailureKind::RateLimited { retry_after_secs },
        LlmError::Unauthorized => FailureKind::Unauthorized,
        LlmError::Transient => FailureKind::Transient,
        LlmError::Rejected | LlmError::UnsupportedCapability(_) => FailureKind::Rejected,
        LlmError::ToolOutcomeUnknown | LlmError::Failed | LlmError::Timeout => FailureKind::Fatal,
    };
    GatewayCallError {
        kind: GatewayCallErrorKind::Attempt(kind),
        account_key: match binding {
            GatewayBinding::Account(account_key) => Some(account_key.clone()),
            GatewayBinding::Pool(_) => None,
        },
        detail: None,
    }
}

#[cfg(test)]
#[path = "gateway_llm_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gateway_llm_gate_tests.rs"]
mod gate_tests;
