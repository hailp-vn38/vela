//! Dynamic [`orchestrator_agent_rs::CustomModelExecutor`] bridge for OAuth-backed
//! [`ResolvedLlmProvider`] instances (`llm_gateway` or `openai` with `gateway_binding`).

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use orchestrator_agent_rs::{
    CustomModelExecutor, GatewayError, ModelRequest, ModelResponse, ModelRole, ModelToolCall,
    ModelUsage, ReasoningEffort, StreamEvent, StreamSink, strip_thinking_blocks,
};
use tokio_util::sync::CancellationToken;

use crate::{
    config::LlmGatewayConfig,
    providers::llm::{
        ChatMessage, LlmError, LlmEvent, LlmGatewayProvider, LlmRequest, ToolCall, ToolDefinition,
        gateway::provider::{NoLeaseKind, WireError},
    },
    services::llm_gateway::{LlmGatewayHub, SharedGatewayHub},
};

use super::provider_catalog::ResolvedLlmProvider;

/// Bridges an OAuth-backed [`ResolvedLlmProvider`] (`llm_gateway` or `openai` with `gateway_binding`)
/// into [`CustomModelExecutor`] so every Root Orchestrator or Sub-Agent turn acquires a fresh 0ms
/// lease from [`LlmGatewayHub`]'s in-RAM snapshot, attaches vendor-specific `extra_headers`,
/// speaks either OpenAI or Anthropic SSE, and reports 429/401 outcomes back to the pool.
pub struct GatewayOrchestratorExecutor {
    fingerprint: String,
    base_config: LlmGatewayConfig,
    provider: LlmGatewayProvider,
    usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    health_observer: Option<Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver>>,
    provider_key: String,
    last_error_detail: Mutex<Option<String>>,
}

impl std::fmt::Debug for GatewayOrchestratorExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayOrchestratorExecutor")
            .field("fingerprint", &self.fingerprint)
            .field("provider_key", &self.provider_key)
            .finish_non_exhaustive()
    }
}

impl GatewayOrchestratorExecutor {
    fn set_error_detail(&self, detail: impl Into<String>) {
        let text = detail.into();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            *self
                .last_error_detail
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = Some(trimmed.to_owned());
        }
    }

    pub fn from_resolved(resolved: &ResolvedLlmProvider) -> Result<Self, LlmError> {
        Self::with_hub(resolved, SharedGatewayHub::global())
    }

    pub fn with_hub(
        resolved: &ResolvedLlmProvider,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        Self::with_hub_and_usage(resolved, hub, None)
    }

    pub fn with_hub_and_usage(
        resolved: &ResolvedLlmProvider,
        hub: Arc<LlmGatewayHub>,
        usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    ) -> Result<Self, LlmError> {
        Self::with_hub_and_observers(resolved, hub, usage_ledger, None)
    }

    pub(crate) fn with_hub_and_observers(
        resolved: &ResolvedLlmProvider,
        hub: Arc<LlmGatewayHub>,
        usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
        health_observer: Option<Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver>>,
    ) -> Result<Self, LlmError> {
        let Some(gateway_binding) = resolved.gateway_binding() else {
            return Err(LlmError::Failed);
        };
        let default_for_binding = hub.default_base_url_for_binding(&gateway_binding);
        let default_openai = crate::config::defaults::default_openai_base_url();
        let base_url = (!resolved.base_url.trim().is_empty())
            .then(|| url::Url::parse(&resolved.base_url))
            .transpose()
            .map_err(|_| LlmError::Failed)?
            .filter(|u| {
                let trimmed = u.as_str().trim_end_matches('/');
                trimmed != default_for_binding.trim_end_matches('/')
                    && !(resolved.adapter == "openai" && *u == default_openai)
            });
        let base_config = LlmGatewayConfig {
            gateway_binding: gateway_binding.clone(),
            model: resolved.model.clone(),
            base_url,
            timeout_ms: resolved.timeout_ms.max(1_000),
            timeout_profile: resolved.timeout_profile,
            first_byte_ms: resolved.first_byte_ms,
            idle_ms: resolved.idle_ms,
            max_total_ms: resolved.max_total_ms,
            max_tokens: Some(resolved.clamped_max_tokens()),
            context_limit_tokens: Some(resolved.clamped_context_limit_tokens()),
            reasoning_effort: resolved.reasoning_effort.clone(),
            temperature_percent: resolved.temperature_percent,
            tags: Some(resolved.tags.clone()),
            account_concurrency: resolved
                .muse_options
                .as_ref()
                .map(|o| o.account_concurrency),
            cdp_port: resolved.muse_options.as_ref().map(|o| o.cdp_port),
            headless: resolved.muse_options.as_ref().map(|o| o.headless),
        };
        let provider = LlmGatewayProvider::with_hub(&base_config, hub)?;
        let fingerprint = format!(
            "llm_gateway:{}:{}",
            gateway_binding.as_config_string(),
            resolved.base_url.trim()
        );
        Ok(Self {
            fingerprint,
            base_config,
            provider,
            usage_ledger,
            health_observer,
            provider_key: resolved.provider_ref.clone(),
            last_error_detail: Mutex::new(None),
        })
    }

    fn record_usage(&self, model: &str, outcome: crate::services::llm_usage::UsageOutcome) {
        if let Some(ledger) = &self.usage_ledger {
            ledger.record(crate::services::llm_usage::UsageEntry {
                provider_key: self.provider_key.clone(),
                provider_id: None,
                model: model.to_owned(),
                source: crate::providers::llm::UsageSource::Job,
                outcome,
            });
        }
    }

    fn observe_health(&self, signal: crate::services::provider::health::HealthSignal) {
        if let (Some(observer), Ok(provider)) = (
            &self.health_observer,
            crate::providers::config_catalog::ProviderRef::parse(&self.provider_key, None),
        ) {
            observer.observe(&provider, signal);
        }
    }
}

/// Models do not know today's date and may reject recent data as being from the future. Only the
/// date is added, so the system prompt stays byte-stable within a day for provider prompt caching.
fn system_with_current_date(system: &str, now: &chrono::DateTime<chrono::FixedOffset>) -> String {
    format!(
        "{system}\n\nCurrent date: {}",
        now.format("%Y-%m-%d (UTC%:z)")
    )
}

#[async_trait::async_trait]
impl CustomModelExecutor for GatewayOrchestratorExecutor {
    fn routing_fingerprint(&self) -> String {
        self.fingerprint.clone()
    }

    fn take_last_error_detail(&self) -> Option<String> {
        self.last_error_detail
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .or_else(|| self.provider.take_last_error_detail())
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        *self
            .last_error_detail
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        self.provider.clear_last_error_detail();

        let mut effective_cfg = self.base_config.clone();
        if !request.model_id.trim().is_empty() {
            effective_cfg.model = request.model_id.trim().to_owned();
        }
        if let Some(max_tok) = request.params.max_output_tokens {
            effective_cfg.max_tokens = Some(max_tok.max(1));
        }
        if let Some(temp) = request.params.temperature {
            effective_cfg.temperature_percent = Some((temp.clamp(0.0, 2.0) * 100.0).round() as u16);
        }
        if let Some(effort) = request.params.reasoning_effort {
            let mapped = match effort {
                ReasoningEffort::Low => "low",
                ReasoningEffort::Medium => "medium",
                ReasoningEffort::High => "high",
            };
            effective_cfg.reasoning_effort = Some(mapped.to_owned());
        }

        let binding_label = effective_cfg.gateway_binding.as_config_string();
        let model_label = effective_cfg.model.clone();

        let mut messages = Vec::with_capacity(request.messages.len() + 1);
        if !request.system.trim().is_empty() {
            messages.push(ChatMessage::System {
                content: system_with_current_date(
                    &request.system,
                    &chrono::Local::now().fixed_offset(),
                ),
            });
        }
        for m in &request.messages {
            match m.role {
                ModelRole::User => {
                    messages.push(ChatMessage::User {
                        content: m.text.clone(),
                    });
                }
                ModelRole::Assistant if m.tool_calls.is_empty() => {
                    messages.push(ChatMessage::AssistantText {
                        content: m.text.clone(),
                    });
                }
                ModelRole::Assistant => {
                    if !m.text.trim().is_empty() {
                        messages.push(ChatMessage::AssistantText {
                            content: m.text.clone(),
                        });
                    }
                    let calls = m
                        .tool_calls
                        .iter()
                        .map(|tc| ToolCall {
                            id: tc.id.clone(),
                            name: tc.name.clone(),
                            arguments: tc.arguments.clone(),
                        })
                        .collect();
                    messages.push(ChatMessage::AssistantToolCalls { calls });
                }
                ModelRole::Tool => {
                    messages.push(ChatMessage::ToolResult {
                        tool_call_id: m.tool_call_id.clone().unwrap_or_default(),
                        content: m.text.clone(),
                    });
                }
            }
        }

        let tools = request
            .tools
            .iter()
            .map(|t| ToolDefinition {
                name: t.name.clone(),
                description: t.description.clone(),
                parameters: t.input_schema.clone(),
            })
            .collect();

        let llm_request = LlmRequest {
            messages,
            tools,
            usage_source: crate::providers::llm::UsageSource::Job,
        };

        let mut stream = tokio::select! {
            () = cancel.cancelled() => return Err(GatewayError::Cancelled),
            res = self.provider.open_chat_stream_with_config(&effective_cfg, &llm_request) => {
                res.map_err(|err| {
                    let wire_detail = self.provider.take_last_error_detail();
                    let fallback = match err {
                        WireError::Unauthorized => format!(
                            "OAuth gateway HTTP 401/403 unauthorized (binding='{binding_label}', model='{model_label}')"
                        ),
                        WireError::NoLease(kind) => format!(
                            "no active OAuth account lease available (binding='{binding_label}', model='{model_label}', kind={kind:?})"
                        ),
                        WireError::RateLimited { retry_after_secs } => format!(
                            "upstream HTTP 429 rate limited (binding='{binding_label}', model='{model_label}', retry_after={retry_after_secs:?}s)"
                        ),
                        WireError::HttpRejected => format!(
                            "upstream HTTP 4xx request rejected (binding='{binding_label}', model='{model_label}')"
                        ),
                        WireError::HttpUnavailable => format!(
                            "upstream HTTP 5xx service unavailable (binding='{binding_label}', model='{model_label}')"
                        ),
                        WireError::Other => format!(
                            "upstream HTTP transport/gateway failure (binding='{binding_label}', model='{model_label}')"
                        ),
                    };
                    self.set_error_detail(wire_detail.unwrap_or(fallback));
                    self.record_usage(&model_label, crate::services::llm_usage::UsageOutcome::Failed);
                    let health_kind = match &err {
                        WireError::Unauthorized | WireError::NoLease(NoLeaseKind::NeedsReauth) => {
                            Some(crate::services::provider::health::HealthSignalKind::Unauthorized)
                        }
                        WireError::RateLimited { .. } | WireError::NoLease(NoLeaseKind::CoolingDown) => {
                            Some(crate::services::provider::health::HealthSignalKind::RateLimited)
                        }
                        WireError::HttpUnavailable | WireError::Other | WireError::NoLease(NoLeaseKind::Unavailable) => {
                            Some(crate::services::provider::health::HealthSignalKind::UpstreamError)
                        }
                        WireError::HttpRejected => None,
                    };
                    if let Some(kind) = health_kind {
                        self.observe_health(crate::services::provider::health::HealthSignal::failure(kind, None));
                    }
                    map_wire_error_to_gateway(err)
                })?
            }
        };

        let mut raw_text = String::new();
        let mut tool_calls = Vec::new();
        let mut usage = None;
        let mut finished = false;

        loop {
            let next_item = tokio::select! {
                () = cancel.cancelled() => return Err(GatewayError::Cancelled),
                item = stream.next() => item,
            };
            let Some(item) = next_item else {
                break;
            };
            let event = match item {
                Ok(ev) => ev,
                Err(llm_err) => {
                    self.record_usage(
                        &model_label,
                        crate::services::llm_usage::UsageOutcome::Failed,
                    );
                    let detail = self.provider.take_last_error_detail().unwrap_or_else(|| {
                        format!(
                            "SSE stream failed mid-response after {} chars and {} tool calls (binding='{binding_label}', model='{model_label}', error={llm_err:?})",
                            raw_text.len(),
                            tool_calls.len()
                        )
                    });
                    self.set_error_detail(detail);
                    if let Some(kind) = crate::providers::llm::metered::classify(&llm_err) {
                        self.observe_health(
                            crate::services::provider::health::HealthSignal::failure(kind, None),
                        );
                    }
                    return Err(map_stream_llm_error_to_gateway(llm_err));
                }
            };
            match event {
                LlmEvent::Activity => {
                    sink(StreamEvent::Activity);
                }
                LlmEvent::TextDelta(delta) => {
                    if !delta.is_empty() {
                        sink(StreamEvent::TextDelta(delta.clone()));
                        raw_text.push_str(&delta);
                    }
                }
                LlmEvent::ToolCall(tc) => {
                    sink(StreamEvent::ToolCallReady {
                        id: tc.id.clone(),
                        name: tc.name.clone(),
                    });
                    tool_calls.push(ModelToolCall {
                        id: tc.id,
                        name: tc.name,
                        arguments: tc.arguments,
                    });
                }
                LlmEvent::Usage(token_usage) => {
                    usage = Some(ModelUsage::new(
                        token_usage.input_tokens,
                        token_usage.output_tokens,
                    ));
                }
                LlmEvent::Finished => {
                    finished = true;
                    break;
                }
            }
        }

        if !finished {
            self.record_usage(
                &model_label,
                crate::services::llm_usage::UsageOutcome::Failed,
            );
            let detail = self.provider.take_last_error_detail().unwrap_or_else(|| {
                format!(
                    "SSE stream closed before completion signal after {} chars and {} tool calls (binding='{binding_label}', model='{model_label}')",
                    raw_text.len(),
                    tool_calls.len()
                )
            });
            self.set_error_detail(detail);
            return Err(GatewayError::Protocol);
        }
        let clean_text = strip_thinking_blocks(&raw_text);
        if clean_text.trim().is_empty() && tool_calls.is_empty() {
            self.record_usage(
                &model_label,
                crate::services::llm_usage::UsageOutcome::Failed,
            );
            let detail = self.provider.take_last_error_detail().unwrap_or_else(|| {
                if !raw_text.trim().is_empty() {
                    format!(
                        "model returned only <think> reasoning ({} chars) with no final text or tool calls (binding='{binding_label}', model='{model_label}')",
                        raw_text.len()
                    )
                } else {
                    format!(
                        "model finished with empty text and no tool calls (binding='{binding_label}', model='{model_label}')"
                    )
                }
            });
            self.set_error_detail(detail);
            return Err(GatewayError::Protocol);
        }
        let finish_reason = if tool_calls.is_empty() {
            "stop".to_owned()
        } else {
            "tool_calls".to_owned()
        };
        let token_usage = usage.map(|usage| crate::providers::llm::TokenUsage {
            input_tokens: usage.input_tokens.unwrap_or_default(),
            output_tokens: usage.output_tokens.unwrap_or_default(),
            cached_input_tokens: None,
            reasoning_tokens: None,
        });
        self.record_usage(
            &model_label,
            crate::services::llm_usage::UsageOutcome::Success(token_usage),
        );
        self.observe_health(crate::services::provider::health::HealthSignal::success(
            None,
        ));
        Ok(ModelResponse {
            text: clean_text,
            finish_reason,
            tool_calls,
            usage,
        })
    }
}

pub(crate) fn map_wire_error_to_gateway(err: WireError) -> GatewayError {
    match err {
        WireError::NoLease(NoLeaseKind::CoolingDown) => GatewayError::RateLimited {
            retry_after_secs: None,
        },
        WireError::RateLimited { retry_after_secs } => {
            GatewayError::RateLimited { retry_after_secs }
        }
        WireError::NoLease(NoLeaseKind::NeedsReauth) | WireError::Unauthorized => {
            GatewayError::Auth
        }
        WireError::HttpRejected => GatewayError::InvalidRequest,
        WireError::NoLease(NoLeaseKind::Unavailable)
        | WireError::HttpUnavailable
        | WireError::Other => GatewayError::Provider,
    }
}

pub(crate) fn map_stream_llm_error_to_gateway(err: LlmError) -> GatewayError {
    match err {
        LlmError::RateLimited { retry_after_secs } => {
            GatewayError::RateLimited { retry_after_secs }
        }
        LlmError::Unauthorized => GatewayError::Auth,
        LlmError::Timeout => GatewayError::Timeout,
        LlmError::Transient => GatewayError::Provider,
        LlmError::Rejected | LlmError::UnsupportedCapability(_) => GatewayError::InvalidRequest,
        LlmError::Failed | LlmError::ToolOutcomeUnknown => GatewayError::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_prompt_states_the_current_date() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-02T16:03:54+07:00").unwrap();
        assert_eq!(
            system_with_current_date("Be helpful.", &now),
            "Be helpful.\n\nCurrent date: 2026-11-02 (UTC+07:00)"
        );
    }

    #[test]
    fn executor_maps_wire_errors() {
        assert_eq!(
            map_wire_error_to_gateway(WireError::RateLimited {
                retry_after_secs: Some(42)
            }),
            GatewayError::RateLimited {
                retry_after_secs: Some(42)
            }
        );
        assert_eq!(
            map_wire_error_to_gateway(WireError::NoLease(NoLeaseKind::CoolingDown)),
            GatewayError::RateLimited {
                retry_after_secs: None
            }
        );
        assert_eq!(
            map_wire_error_to_gateway(WireError::NoLease(NoLeaseKind::NeedsReauth)),
            GatewayError::Auth
        );
        assert_eq!(
            map_wire_error_to_gateway(WireError::HttpRejected),
            GatewayError::InvalidRequest
        );
        assert_eq!(
            map_wire_error_to_gateway(WireError::HttpUnavailable),
            GatewayError::Provider
        );
        assert_ne!(
            map_wire_error_to_gateway(WireError::HttpUnavailable),
            map_wire_error_to_gateway(WireError::HttpRejected)
        );
        assert_eq!(
            map_stream_llm_error_to_gateway(LlmError::RateLimited {
                retry_after_secs: Some(3600)
            }),
            GatewayError::RateLimited {
                retry_after_secs: Some(3600)
            }
        );
        assert_eq!(
            map_stream_llm_error_to_gateway(LlmError::Timeout),
            GatewayError::Timeout
        );
        assert_eq!(
            map_stream_llm_error_to_gateway(LlmError::Transient),
            GatewayError::Provider
        );
        assert_eq!(
            map_stream_llm_error_to_gateway(LlmError::Unauthorized),
            GatewayError::Auth
        );
    }
}
