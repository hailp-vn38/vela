use std::sync::{Arc, OnceLock};

use crate::{
    providers::factory::PersistMuseRuntimeCredential,
    providers::llm::{
        AgentTaskProvider, DurableMediaProvider, LlmCapabilityTag, LlmError, LlmEventStream,
        LlmOperation, LlmOutput, LlmProvider, LlmRequest, capability_tags_support,
        effective_capability_tags,
    },
    services::llm_gateway::{GatewayBinding, GatewayLeases, GatewayVendor},
};

use super::super::config::LlmGatewayConfig;
use super::{GatewayHttpProvider, muse_provider::MuseProvider};

enum BoundProvider {
    Http {
        provider: GatewayHttpProvider,
        vendor: GatewayVendor,
    },
    Muse(MuseProvider),
}

impl BoundProvider {
    fn vendor(&self) -> GatewayVendor {
        match self {
            Self::Http { vendor, .. } => *vendor,
            Self::Muse(_) => GatewayVendor::Muse,
        }
    }

    fn as_llm(&self) -> &dyn LlmProvider {
        match self {
            Self::Http { provider, .. } => provider,
            Self::Muse(provider) => provider,
        }
    }
}

pub struct LateBoundGatewayProvider {
    adapter_name: &'static str,
    config: LlmGatewayConfig,
    leases: Arc<GatewayLeases>,
    tags: Vec<LlmCapabilityTag>,
    inner: OnceLock<Result<BoundProvider, LlmError>>,
    muse_transport: Option<Arc<dyn super::super::muse::client::MuseVmTransport>>,
    persist_muse_runtime_credential: PersistMuseRuntimeCredential,
}

impl LateBoundGatewayProvider {
    pub(crate) fn new(
        config: &LlmGatewayConfig,
        leases: Arc<GatewayLeases>,
        adapter_name: &'static str,
        persist_muse_runtime_credential: PersistMuseRuntimeCredential,
    ) -> Result<Self, LlmError> {
        if !config.valid() {
            return Err(LlmError::Failed);
        }
        Ok(Self {
            adapter_name,
            config: config.clone(),
            leases,
            tags: effective_capability_tags(config.tags.as_deref()),
            inner: OnceLock::new(),
            muse_transport: None,
            persist_muse_runtime_credential,
        })
    }

    #[cfg(test)]
    pub(crate) fn set_muse_transport_for_test(
        &mut self,
        muse_transport: Arc<dyn super::super::muse::client::MuseVmTransport>,
    ) {
        self.muse_transport = Some(muse_transport);
    }

    fn bind(&self) -> Result<Option<&BoundProvider>, LlmError> {
        let Some(current_vendor) = self.leases.vendor_of(&self.config.gateway_binding) else {
            return Ok(None);
        };
        let bound = self.inner.get_or_init(|| {
            if current_vendor == GatewayVendor::Muse {
                MuseProvider::new(
                    &self.config,
                    Arc::clone(&self.leases),
                    self.adapter_name,
                    self.muse_transport.clone(),
                    Arc::clone(&self.persist_muse_runtime_credential),
                )
                .map(BoundProvider::Muse)
            } else {
                GatewayHttpProvider::with_leases_and_adapter(
                    &self.config,
                    Arc::clone(&self.leases),
                    self.adapter_name,
                    current_vendor,
                )
                .map(|provider| BoundProvider::Http {
                    provider,
                    vendor: current_vendor,
                })
            }
        });
        let bound = bound.as_ref().map_err(|error| error.clone())?;
        if bound.vendor() != current_vendor {
            if let GatewayBinding::Account(account_key) = &self.config.gateway_binding {
                tracing::warn!(
                    event = "llm_gateway_vendor_binding_changed",
                    account_key,
                    bound_vendor = ?bound.vendor(),
                    current_vendor = ?current_vendor,
                    "Gateway provider remains bound to its original account vendor"
                );
            }
            return Err(LlmError::Rejected);
        }
        Ok(Some(bound))
    }

    fn unbound_supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        !matches!(tag, LlmCapabilityTag::Audio | LlmCapabilityTag::Embedding)
            && capability_tags_support(&self.tags, tag)
    }

    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<super::GatewayCallStream, crate::services::llm_gateway::GatewayCallError> {
        use crate::services::llm_gateway::{GatewayCallError, GatewayCallErrorKind, NoLease};

        let bound = self.bind().map_err(|error| {
            super::gateway_call_error_from_llm(error, &effective_cfg.gateway_binding)
        })?;
        let Some(bound) = bound else {
            return Err(GatewayCallError {
                kind: GatewayCallErrorKind::NoLease(NoLease::Unavailable),
                account_key: match &effective_cfg.gateway_binding {
                    GatewayBinding::Account(key) => Some(key.clone()),
                    GatewayBinding::Pool(_) => None,
                },
                detail: Some(format!(
                    "no active OAuth account lease available for gateway binding '{}' (Unavailable)",
                    effective_cfg.gateway_binding.as_config_string()
                )),
            });
        };
        match bound {
            BoundProvider::Http { provider, .. } => {
                provider
                    .open_chat_stream_call(effective_cfg, request, strict_completion)
                    .await
            }
            BoundProvider::Muse(provider) => {
                let detail_sink = super::new_call_detail_sink();
                let events = provider.stream(request.clone()).await.map_err(|error| {
                    super::gateway_call_error_from_llm(error, &effective_cfg.gateway_binding)
                })?;
                // Muse failures carry no wire detail, so scope a per-call summary to this call's
                // own sink for the executor instead of dropping it.
                let failure_sink = std::sync::Arc::clone(&detail_sink);
                let events = futures_util::StreamExt::inspect(events, move |item| {
                    if let Err(error) = item {
                        super::record_call_detail(
                            &failure_sink,
                            format!("Muse workflow failed ({error:?})"),
                        );
                    }
                });
                Ok(super::GatewayCallStream {
                    events: Box::pin(events),
                    account_key: None,
                    detail_sink,
                })
            }
        }
    }
}

#[async_trait::async_trait]
impl LlmProvider for LateBoundGatewayProvider {
    fn agent_task(&self) -> Option<&dyn AgentTaskProvider> {
        self.bind()
            .ok()
            .flatten()
            .and_then(|provider| provider.as_llm().agent_task())
    }

    fn durable_media(&self) -> Option<&dyn DurableMediaProvider> {
        self.bind()
            .ok()
            .flatten()
            .and_then(|provider| provider.as_llm().durable_media())
    }

    fn supports_tools(&self) -> bool {
        self.bind()
            .ok()
            .flatten()
            .is_none_or(|provider| provider.as_llm().supports_tools())
    }

    fn adapter(&self) -> &'static str {
        self.adapter_name
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        self.bind()
            .ok()
            .flatten()
            .map_or(&self.tags, |provider| provider.as_llm().capability_tags())
    }

    fn supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        self.bind().ok().flatten().map_or_else(
            || self.unbound_supports_tag(tag),
            |provider| provider.as_llm().supports_tag(tag),
        )
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.bind()?
            .ok_or(LlmError::Rejected)?
            .as_llm()
            .stream(request)
            .await
    }

    async fn execute_operation(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        self.bind()?
            .ok_or(LlmError::Rejected)?
            .as_llm()
            .execute_operation(operation)
            .await
    }
}
