use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    providers::factory::PersistMuseRuntimeCredential,
    providers::llm::{
        DurableMediaProvider, LlmCapabilityTag, LlmError, LlmEventStream, LlmOperation, LlmOutput,
        LlmProvider, LlmRequest, MAX_REFERENCE_IMAGES, collect_chat_stream,
    },
    services::llm_gateway::{GatewayBinding, GatewayLeases, GatewayVendor},
};

use super::super::{
    config::LlmGatewayConfig,
    muse::{
        client::MuseVmTransport,
        pool::VideoRequestSignature,
        workflow::{
            ChatSignal, MediaBatch, MediaKind, format_image_prompt, format_video_batches,
            run_chat_turn_once,
        },
    },
};

pub struct MuseProvider {
    pub(super) adapter_name: &'static str,
    pub(in crate::providers::llm::gateway) config: LlmGatewayConfig,
    pub(super) leases: Arc<GatewayLeases>,
    #[cfg(test)]
    pub(in crate::providers::llm::gateway) hub:
        Option<Arc<crate::services::llm_gateway::LlmGatewayHub>>,
    pub(super) http: reqwest::Client,
    pub(super) tags: Vec<LlmCapabilityTag>,
    pub(super) muse_transport: Option<Arc<dyn MuseVmTransport>>,
    pub(super) persist_muse_runtime_credential: PersistMuseRuntimeCredential,
}

impl std::fmt::Debug for MuseProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MuseProvider")
            .field("adapter_name", &self.adapter_name)
            .field("config", &self.config)
            .finish()
    }
}

impl MuseProvider {
    pub(super) fn build_context(&self) -> crate::providers::ProviderBuildContext {
        crate::providers::ProviderBuildContext {
            gateway: Arc::clone(&self.leases),
            persist_muse_runtime_credential: Arc::clone(&self.persist_muse_runtime_credential),
        }
    }

    pub(super) fn new(
        config: &LlmGatewayConfig,
        leases: Arc<GatewayLeases>,
        adapter_name: &'static str,
        muse_transport: Option<Arc<dyn MuseVmTransport>>,
        persist_muse_runtime_credential: PersistMuseRuntimeCredential,
    ) -> Result<Self, LlmError> {
        if !config.valid() {
            return Err(LlmError::Failed);
        }
        let limits = config.resolved_limits();
        let read_timeout = limits.first_byte.max(limits.idle) + Duration::from_secs(30);
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(read_timeout)
            .build()
            .map_err(|_| LlmError::Failed)?;
        Ok(Self {
            adapter_name,
            config: config.clone(),
            leases,
            #[cfg(test)]
            hub: None,
            http,
            tags: vec![
                LlmCapabilityTag::Chat,
                LlmCapabilityTag::Vision,
                LlmCapabilityTag::Image,
                LlmCapabilityTag::Video,
            ],
            muse_transport,
            persist_muse_runtime_credential,
        })
    }

    pub(super) fn ensure_muse_vendor(&self, binding: &GatewayBinding) -> Result<(), LlmError> {
        let current = self.leases.vendor_of(binding);
        if current == Some(GatewayVendor::Muse) {
            return Ok(());
        }
        if let GatewayBinding::Account(account_key) = binding {
            tracing::warn!(
                event = "llm_gateway_vendor_binding_changed",
                account_key,
                bound_vendor = ?GatewayVendor::Muse,
                current_vendor = ?current,
                "Gateway provider remains bound to its original account vendor"
            );
        }
        Err(LlmError::Rejected)
    }

    pub(super) async fn run_muse_vision(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, LlmError> {
        let timeout = Duration::from_millis(self.config.timeout_ms.max(1_000));
        let image = crate::providers::llm::ReferenceImage {
            bytes: image_bytes.to_vec(),
            mime_type: mime_type.to_owned(),
        };
        let request = LlmRequest::text_turn(prompt.to_owned());
        let started = Arc::new(AtomicBool::new(false));
        let started_flag = Arc::clone(&started);
        let text = self
            .run_muse_operation(&self.config.gateway_binding, started, |pool| {
                let request = &request;
                let image = std::slice::from_ref(&image);
                let started_flag = Arc::clone(&started_flag);
                async move {
                    run_chat_turn_once(&pool, request, image, timeout, |signal| {
                        if matches!(signal, ChatSignal::Activity | ChatSignal::Delta(_)) {
                            started_flag.store(true, Ordering::Relaxed);
                        }
                    })
                    .await
                }
            })
            .await?;
        Ok(LlmOutput::Text(text))
    }
}

#[async_trait::async_trait]
impl LlmProvider for MuseProvider {
    fn agent_task(&self) -> Option<&dyn crate::providers::llm::AgentTaskProvider> {
        Some(self)
    }

    fn durable_media(&self) -> Option<&dyn DurableMediaProvider> {
        Some(self)
    }

    fn supports_tools(&self) -> bool {
        false
    }

    fn adapter(&self) -> &'static str {
        self.adapter_name
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        &self.tags
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.ensure_muse_vendor(&self.config.gateway_binding)?;
        self.ensure_tag(LlmCapabilityTag::Chat)?;
        Ok(self.spawn_muse_chat_stream(&self.config, &request))
    }

    async fn execute_operation(&self, op: LlmOperation) -> Result<LlmOutput, LlmError> {
        self.ensure_muse_vendor(&self.config.gateway_binding)?;
        match op {
            LlmOperation::Chat { request, reasoning } => {
                self.ensure_tag(LlmCapabilityTag::Chat)?;
                let mut effective_cfg = self.config.clone();
                if reasoning && effective_cfg.reasoning_effort.is_none() {
                    effective_cfg.reasoning_effort = Some("medium".to_owned());
                }
                let output =
                    collect_chat_stream(self.spawn_muse_chat_stream(&effective_cfg, &request))
                        .await?;
                if matches!(&output, LlmOutput::Text(text) if text.trim().is_empty()) {
                    return Err(LlmError::Rejected);
                }
                Ok(output)
            }
            LlmOperation::Vision {
                prompt,
                image_bytes,
                mime_type,
            } => {
                self.ensure_tag(LlmCapabilityTag::Vision)?;
                tokio::time::timeout(
                    self.config.resolved_limits().max_total,
                    self.run_muse_vision(&prompt, &image_bytes, &mime_type),
                )
                .await
                .map_err(|_| LlmError::Timeout)?
            }
            LlmOperation::ImageGeneration {
                prompt,
                width,
                height,
                reference_images,
                transparent_background,
            } => {
                self.ensure_tag(LlmCapabilityTag::Image)?;
                if reference_images.len() > MAX_REFERENCE_IMAGES {
                    return Err(LlmError::Rejected);
                }
                let batches = [MediaBatch {
                    prompt: format_image_prompt(&prompt, width, height, transparent_background),
                    target_secs: None,
                }];
                self.run_muse_media(
                    MediaKind::Image,
                    &batches,
                    &reference_images,
                    transparent_background,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            LlmOperation::VideoGeneration {
                prompt,
                width,
                height,
                duration_secs,
                first_frame,
                continuation_key,
            } => {
                self.ensure_tag(LlmCapabilityTag::Video)?;
                let Some(batches) = format_video_batches(&prompt, width, height, duration_secs)
                else {
                    return Err(LlmError::Rejected);
                };
                let images = first_frame.into_iter().collect::<Vec<_>>();
                let request_sig = Some(VideoRequestSignature {
                    prompt,
                    duration_secs,
                });
                self.run_muse_media(
                    MediaKind::Video,
                    &batches,
                    &images,
                    false,
                    continuation_key,
                    request_sig,
                    None,
                    None,
                )
                .await
            }
            _ => Err(LlmError::UnsupportedCapability(op.required_tag().as_str())),
        }
    }
}

#[cfg(test)]
impl MuseProvider {
    pub(crate) fn test_hub(&self) -> &Arc<crate::services::llm_gateway::LlmGatewayHub> {
        self.hub
            .as_ref()
            .expect("test constructor injects the fixture hub")
    }
}
