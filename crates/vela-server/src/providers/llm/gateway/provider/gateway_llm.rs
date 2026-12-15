//! The provider for `gateway:<model ref>`. A Muse model is served by `MuseProvider`; every other
//! vendor goes through the `llm_gateway` facade, which reads the model's catalog row on each call.

use std::sync::Arc;

use crate::{
    providers::{
        ProviderBuildContext,
        llm::{
            LlmCapabilityTag, LlmError, LlmEventStream, LlmOperation, LlmOutput, LlmProvider,
            LlmRequest, capability_tags_support, collect_chat_stream, effective_capability_tags,
        },
    },
    services::llm_gateway::{CallMode, Gateway, GatewayCallError, GatewayVendor, ModelRef},
};

use super::super::config::LlmGatewayConfig;
use super::{
    GatewayCallStream, MuseProvider, gateway_call_error_from_llm, gateway_read_timeout,
    log_gateway_call_error, new_call_detail_sink,
};

const ADAPTER: &str = "gateway";

enum Backend {
    Muse(Box<MuseProvider>),
    Facade(Gateway),
}

/// One provider type for every `gateway:` ref. It is built once per model ref.
pub struct GatewayLlmProvider {
    model: ModelRef,
    config: LlmGatewayConfig,
    tags: Vec<LlmCapabilityTag>,
    backend: Backend,
}

impl GatewayLlmProvider {
    /// Builds the provider for `model`. `config` carries the model's limits and tags, and its
    /// binding is `model.binding()`.
    pub fn new(
        model: &ModelRef,
        config: &LlmGatewayConfig,
        context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        if !config.valid() {
            return Err(LlmError::Failed);
        }
        let leases = Arc::clone(&context.gateway);
        let backend = if model.vendor() == GatewayVendor::Muse {
            Backend::Muse(Box::new(MuseProvider::new(
                config,
                leases,
                ADAPTER,
                None,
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
        })
    }

    /// Opens the upstream stream for the agent route. Errors keep their gateway classification,
    /// which the route maps to an agent error.
    pub(crate) async fn open_chat_stream_call(
        &self,
        request: &LlmRequest,
        mode: CallMode,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        match &self.backend {
            Backend::Muse(provider) => Ok(GatewayCallStream {
                events: provider.stream(request.clone()).await.map_err(|error| {
                    gateway_call_error_from_llm(error, &self.config.gateway_binding)
                })?,
                account_key: None,
                detail_sink: new_call_detail_sink(),
            }),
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
    fn agent_task(&self) -> Option<&dyn crate::providers::llm::AgentTaskProvider> {
        match &self.backend {
            Backend::Muse(provider) => provider.agent_task(),
            Backend::Facade(_) => None,
        }
    }

    fn durable_media(&self) -> Option<&dyn crate::providers::llm::DurableMediaProvider> {
        match &self.backend {
            Backend::Muse(provider) => provider.durable_media(),
            Backend::Facade(_) => None,
        }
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
            Backend::Muse(provider) => provider.stream(request).await,
            Backend::Facade(_) => {
                self.ensure_tag(LlmCapabilityTag::Chat)?;
                self.open_chat_stream(request, false).await
            }
        }
    }

    async fn execute_operation(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        let gateway = match &self.backend {
            Backend::Muse(provider) => return provider.execute_operation(operation).await,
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

#[cfg(test)]
#[path = "gateway_llm_tests.rs"]
mod tests;
