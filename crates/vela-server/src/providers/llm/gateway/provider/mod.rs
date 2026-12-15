mod chat;
mod late_bound;
mod muse_ops;
mod muse_provider;
mod muse_task;
#[cfg(test)]
mod test_support;
mod vision;
mod wire;

use std::{sync::Arc, time::Duration};

use crate::{
    config::{LlmInstanceConfig, OpenAiConfig},
    providers::{
        LlmFactory, ProviderBuildContext, ProviderLoadError,
        llm::{
            LlmCapabilityTag, LlmError, LlmEventStream, LlmOperation, LlmOutput, LlmProvider,
            LlmRequest, capability_tags_support, collect_chat_stream, effective_capability_tags,
        },
    },
    services::llm_gateway::{
        GatewayBinding, GatewayCallError, GatewayCallErrorKind, GatewayLeases, GatewayVendor,
        NoLease,
    },
};

use super::config::{ADAPTER_NAME, LlmGatewayConfig};

pub(crate) use crate::services::llm_gateway::FailureKind;

pub(crate) use wire::{
    ActivityThrottle, CallDetailSink, apply_lease_headers, check_wire_status, drain_next_sse_line,
    extract_sse_error_detail, new_call_detail_sink, next_chunk, parse_tool_arguments,
    record_call_detail, summarize_error_body, take_call_detail,
};

impl From<GatewayCallError> for LlmError {
    fn from(error: GatewayCallError) -> Self {
        match error.kind {
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => LlmError::RateLimited {
                retry_after_secs: None,
            },
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
            | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => LlmError::Unauthorized,
            GatewayCallErrorKind::NoLease(NoLease::Unavailable)
            | GatewayCallErrorKind::Attempt(FailureKind::Rejected) => LlmError::Rejected,
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            GatewayCallErrorKind::Attempt(FailureKind::Transient) => LlmError::Transient,
            GatewayCallErrorKind::Attempt(FailureKind::Fatal) => LlmError::Failed,
        }
    }
}

fn build_gateway_http_client(config: &LlmGatewayConfig) -> Result<reqwest::Client, LlmError> {
    let limits = config.resolved_limits();
    let read_timeout = limits.first_byte.max(limits.idle) + Duration::from_secs(30);
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(read_timeout)
        .build()
        .map_err(|_| LlmError::Failed)
}

fn default_tags_for_config(config: &LlmGatewayConfig) -> Vec<LlmCapabilityTag> {
    if let Some(ref tags) = config.tags
        && !tags.is_empty()
    {
        return effective_capability_tags(Some(tags));
    }
    effective_capability_tags(config.tags.as_deref())
}

pub struct GatewayHttpProvider {
    pub(super) adapter_name: &'static str,
    pub(super) config: LlmGatewayConfig,
    pub(super) leases: Arc<GatewayLeases>,
    pub(super) bound_vendor: GatewayVendor,
    /// Wire adapter selected once from `bound_vendor` when the provider is built.
    pub(super) wire: &'static dyn super::wire::WireAdapter,
    pub(super) http: reqwest::Client,
    pub(super) tags: Vec<LlmCapabilityTag>,
}

pub use late_bound::LateBoundGatewayProvider;
pub use muse_provider::MuseProvider;

pub enum GatewayProvider {
    Http(GatewayHttpProvider),
    Muse(MuseProvider),
    LateBound(Box<LateBoundGatewayProvider>),
}

pub type LlmGatewayProvider = GatewayProvider;

pub(crate) struct GatewayCallStream {
    pub(crate) events: crate::providers::llm::LlmEventStream,
    pub(crate) account_key: Option<String>,
    pub(crate) detail_sink: CallDetailSink,
}

pub(crate) fn log_gateway_call_error(error: &crate::services::llm_gateway::GatewayCallError) {
    if error.detail.is_some() {
        tracing::warn!(
            event = "llm_gateway_call_failed",
            account_key = error.account_key.as_deref().unwrap_or("unknown"),
            detail = error.detail.as_deref().unwrap_or_default(),
            "LLM Gateway call failed"
        );
    }
}

fn gateway_call_error_from_llm(
    error: LlmError,
    binding: &GatewayBinding,
) -> crate::services::llm_gateway::GatewayCallError {
    use crate::services::llm_gateway::{GatewayCallError, GatewayCallErrorKind};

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

impl std::fmt::Debug for GatewayCallStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayCallStream")
            .field("account_key", &self.account_key)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for GatewayHttpProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayHttpProvider")
            .field("adapter_name", &self.adapter_name)
            .field("config", &self.config)
            .finish()
    }
}

impl GatewayHttpProvider {
    pub(super) fn with_leases_and_adapter(
        config: &LlmGatewayConfig,
        leases: Arc<GatewayLeases>,
        adapter_name: &'static str,
        bound_vendor: GatewayVendor,
    ) -> Result<Self, LlmError> {
        if !config.valid() {
            return Err(LlmError::Failed);
        }
        let wire = super::wire::adapter_for(bound_vendor).ok_or(LlmError::Failed)?;
        let mut config = config.clone();
        config.normalize_endpoint_for(bound_vendor);
        let http = build_gateway_http_client(&config)?;
        let tags = default_tags_for_config(&config);
        Ok(Self {
            adapter_name,
            config,
            leases,
            bound_vendor,
            wire,
            http,
            tags,
        })
    }

    pub(super) fn ensure_bound_vendor(&self) -> Result<(), LlmError> {
        let current = self.leases.vendor_of(&self.config.gateway_binding);
        if current == Some(self.bound_vendor) {
            return Ok(());
        }
        if let GatewayBinding::Account(account_key) = &self.config.gateway_binding {
            tracing::warn!(
                event = "llm_gateway_vendor_binding_changed",
                account_key,
                bound_vendor = ?self.bound_vendor,
                current_vendor = ?current,
                "Gateway provider remains bound to its original account vendor"
            );
        }
        Err(LlmError::Rejected)
    }
}

impl GatewayProvider {
    fn as_llm(&self) -> &dyn LlmProvider {
        match self {
            Self::Http(provider) => provider,
            Self::Muse(provider) => provider,
            Self::LateBound(provider) => provider.as_ref(),
        }
    }

    pub fn from_config_with_context(
        config: &LlmGatewayConfig,
        context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        build_provider(config, context, ADAPTER_NAME)
    }

    pub fn from_openai_config_with_context(
        config: &OpenAiConfig,
        context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        let Some(ref binding) = config.gateway_binding else {
            return Err(LlmError::Failed);
        };
        let gw_cfg = LlmGatewayConfig {
            gateway_binding: binding.clone(),
            model: config.model.clone(),
            base_url: Some(config.base_url.clone()),
            timeout_ms: config.timeout_ms,
            timeout_profile: config.timeout_profile,
            first_byte_ms: config.first_byte_ms,
            idle_ms: config.idle_ms,
            max_total_ms: config.max_total_ms,
            max_tokens: config.max_tokens,
            context_limit_tokens: config.context_limit_tokens,
            reasoning_effort: config.reasoning_effort.clone(),
            temperature_percent: config.temperature_percent,
            tags: config.tags.clone(),
            account_concurrency: None,
            cdp_port: None,
            headless: None,
        };
        build_provider(&gw_cfg, context, "openai")
    }

    #[cfg(test)]
    pub(crate) fn from_openai_config_with_leases(
        config: &OpenAiConfig,
        leases: Arc<GatewayLeases>,
    ) -> Result<Self, LlmError> {
        let context = ProviderBuildContext::with_gateway(leases);
        Self::from_openai_config_with_context(config, &context)
    }

    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<GatewayCallStream, crate::services::llm_gateway::GatewayCallError> {
        match self {
            Self::Http(provider) => {
                provider
                    .open_chat_stream_call(effective_cfg, request, strict_completion)
                    .await
            }
            Self::Muse(provider) => Ok(GatewayCallStream {
                events: provider.stream(request.clone()).await.map_err(|error| {
                    gateway_call_error_from_llm(error, &effective_cfg.gateway_binding)
                })?,
                account_key: None,
                detail_sink: new_call_detail_sink(),
            }),
            Self::LateBound(provider) => {
                provider
                    .open_chat_stream_call(effective_cfg, request, strict_completion)
                    .await
            }
        }
    }
}

#[async_trait::async_trait]
impl LlmProvider for GatewayProvider {
    fn agent_task(&self) -> Option<&dyn crate::providers::llm::AgentTaskProvider> {
        self.as_llm().agent_task()
    }

    fn durable_media(&self) -> Option<&dyn crate::providers::llm::DurableMediaProvider> {
        self.as_llm().durable_media()
    }

    fn supports_tools(&self) -> bool {
        self.as_llm().supports_tools()
    }

    fn adapter(&self) -> &'static str {
        self.as_llm().adapter()
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        self.as_llm().capability_tags()
    }

    fn supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        self.as_llm().supports_tag(tag)
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.as_llm().stream(request).await
    }

    async fn execute_operation(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        self.as_llm().execute_operation(operation).await
    }
}

#[async_trait::async_trait]
impl LlmProvider for GatewayHttpProvider {
    fn supports_tools(&self) -> bool {
        true
    }

    fn adapter(&self) -> &'static str {
        self.adapter_name
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        &self.tags
    }

    fn supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        if matches!(tag, LlmCapabilityTag::Audio | LlmCapabilityTag::Embedding) {
            return false;
        }
        capability_tags_support(&self.tags, tag)
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.ensure_bound_vendor()?;
        self.ensure_tag(LlmCapabilityTag::Chat)?;
        self.open_chat_stream(request, false).await
    }

    async fn execute_operation(&self, op: LlmOperation) -> Result<LlmOutput, LlmError> {
        self.ensure_bound_vendor()?;
        match op {
            LlmOperation::Chat { request, reasoning } => {
                let required = if reasoning {
                    LlmCapabilityTag::Reasoning
                } else {
                    LlmCapabilityTag::Chat
                };
                self.ensure_tag(required)?;
                let stream = self.open_chat_stream(request, reasoning).await?;
                let out = collect_chat_stream(stream).await?;
                Ok(out)
            }
            LlmOperation::Vision {
                prompt,
                image_bytes,
                mime_type,
            } => {
                self.ensure_tag(LlmCapabilityTag::Vision)?;
                let max_total = self.config.resolved_limits().max_total;
                tokio::time::timeout(
                    max_total,
                    self.run_vision(&prompt, &image_bytes, &mime_type),
                )
                .await
                .map_err(|_| LlmError::Timeout)?
            }
            _ => Err(LlmError::UnsupportedCapability(op.required_tag().as_str())),
        }
    }
}

pub struct LlmGatewayFactory;

impl LlmFactory for LlmGatewayFactory {
    fn adapter(&self) -> &'static str {
        ADAPTER_NAME
    }

    fn build(
        &self,
        config: &LlmInstanceConfig,
        context: &ProviderBuildContext,
    ) -> Result<Arc<dyn LlmProvider>, ProviderLoadError> {
        let LlmInstanceConfig::LlmGateway(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "llm_gateway factory received another adapter config".into(),
            ));
        };
        if !options.valid() {
            return Err(ProviderLoadError::Configuration(
                "invalid llm_gateway configuration".into(),
            ));
        };
        build_provider(options, context, ADAPTER_NAME)
            .map(|provider| Arc::new(provider) as Arc<dyn LlmProvider>)
            .map_err(|_| {
                ProviderLoadError::Provider("llm_gateway provider initialization failed".into())
            })
    }
}

pub(super) static FACTORY: LlmGatewayFactory = LlmGatewayFactory;

fn build_provider(
    config: &LlmGatewayConfig,
    context: &ProviderBuildContext,
    adapter_name: &'static str,
) -> Result<GatewayProvider, LlmError> {
    let leases = Arc::clone(&context.gateway);
    match leases.vendor_of(&config.gateway_binding) {
        Some(GatewayVendor::Muse) => muse_provider::MuseProvider::new(
            config,
            leases,
            adapter_name,
            None,
            Arc::clone(&context.persist_muse_runtime_credential),
        )
        .map(GatewayProvider::Muse),
        Some(vendor) => {
            GatewayHttpProvider::with_leases_and_adapter(config, leases, adapter_name, vendor)
                .map(GatewayProvider::Http)
        }
        None => late_bound::LateBoundGatewayProvider::new(
            config,
            leases,
            adapter_name,
            Arc::clone(&context.persist_muse_runtime_credential),
        )
        .map(|provider| GatewayProvider::LateBound(Box::new(provider))),
    }
}
