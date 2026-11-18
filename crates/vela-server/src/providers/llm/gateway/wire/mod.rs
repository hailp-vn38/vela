use crate::{
    providers::llm::{LlmEventStream, LlmOutput, LlmRequest},
    services::llm_gateway::{AttemptFailure, FailureKind, GatewayLease, GatewayVendor},
};

use super::{
    config::LlmGatewayConfig,
    provider::{CallDetailSink, take_call_detail},
};

pub(crate) struct WireCtx<'a> {
    pub http: &'a reqwest::Client,
    pub endpoint: &'a str,
    pub lease: &'a GatewayLease,
    pub cfg: &'a LlmGatewayConfig,
    pub detail_sink: &'a CallDetailSink,
}

#[async_trait::async_trait]
pub(crate) trait WireAdapter: Send + Sync {
    async fn open_chat(
        &self,
        ctx: &WireCtx<'_>,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, AttemptFailure>;

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure>;
}

#[derive(Clone, Copy)]
struct AnthropicAdapter;
#[derive(Clone, Copy)]
struct CodexAdapter;
#[derive(Clone, Copy)]
struct GeminiAdapter;
#[derive(Clone, Copy)]
struct CopilotAdapter;

static ANTHROPIC: AnthropicAdapter = AnthropicAdapter;
static CODEX: CodexAdapter = CodexAdapter;
static GEMINI: GeminiAdapter = GeminiAdapter;
static COPILOT: CopilotAdapter = CopilotAdapter;

/// The provider uses this fallback until it stores a vendor-selected adapter at build time.
pub(crate) fn adapter_for(vendor: GatewayVendor) -> Option<&'static dyn WireAdapter> {
    match vendor {
        GatewayVendor::Anthropic => Some(&ANTHROPIC),
        GatewayVendor::OpenaiCodex => Some(&CODEX),
        GatewayVendor::Gemini => Some(&GEMINI),
        GatewayVendor::GithubCopilot => Some(&COPILOT),
        GatewayVendor::Muse => None,
    }
}

fn attempt_failure(kind: FailureKind, sink: &CallDetailSink) -> AttemptFailure {
    AttemptFailure {
        kind,
        committed: false,
        detail: take_call_detail(sink),
    }
}

fn with_detail<T>(
    result: Result<T, FailureKind>,
    sink: &CallDetailSink,
) -> Result<T, AttemptFailure> {
    result.map_err(|kind| attempt_failure(kind, sink))
}

#[async_trait::async_trait]
impl WireAdapter for AnthropicAdapter {
    async fn open_chat(
        &self,
        ctx: &WireCtx<'_>,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, AttemptFailure> {
        let result = super::wire_anthropic::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
        )
        .await;
        with_detail(result, ctx.detail_sink)
    }

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure> {
        let result = super::wire_anthropic::execute_vision(ctx, prompt, image, mime).await;
        with_detail(result, ctx.detail_sink)
    }
}

#[async_trait::async_trait]
impl WireAdapter for CodexAdapter {
    async fn open_chat(
        &self,
        ctx: &WireCtx<'_>,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, AttemptFailure> {
        let result = super::wire_codex::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink.clone(),
        )
        .await;
        with_detail(result, ctx.detail_sink)
    }

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure> {
        let result = super::wire_codex::execute_vision(ctx, prompt, image, mime).await;
        with_detail(result, ctx.detail_sink)
    }
}

#[async_trait::async_trait]
impl WireAdapter for GeminiAdapter {
    async fn open_chat(
        &self,
        ctx: &WireCtx<'_>,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, AttemptFailure> {
        let result = super::wire_gemini::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
        )
        .await;
        with_detail(result, ctx.detail_sink)
    }

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure> {
        let result = super::wire_gemini::execute_vision(ctx, prompt, image, mime).await;
        with_detail(result, ctx.detail_sink)
    }
}

#[async_trait::async_trait]
impl WireAdapter for CopilotAdapter {
    async fn open_chat(
        &self,
        ctx: &WireCtx<'_>,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, AttemptFailure> {
        let result = super::wire_openai::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
        )
        .await;
        with_detail(result, ctx.detail_sink)
    }

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure> {
        let result = super::wire_openai::execute_vision(ctx, prompt, image, mime).await;
        with_detail(result, ctx.detail_sink)
    }
}

pub(crate) fn classify_default_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    match status {
        401 => FailureKind::Unauthorized,
        408 => FailureKind::Fatal,
        429 => FailureKind::RateLimited { retry_after_secs },
        500..=599 => FailureKind::Transient,
        100..=499 => FailureKind::Rejected,
        _ => FailureKind::Fatal,
    }
}

pub(crate) fn classify_codex_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    match status {
        401 | 403 => FailureKind::Unauthorized,
        _ => classify_default_status(status, retry_after_secs),
    }
}

pub(crate) fn classify_gemini_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    match status {
        403 => FailureKind::Rejected,
        _ => classify_default_status(status, retry_after_secs),
    }
}

#[cfg(test)]
mod tests {
    use crate::services::llm_gateway::FailureKind;

    use super::{
        adapter_for, classify_codex_status, classify_default_status, classify_gemini_status,
    };

    #[test]
    fn adapter_lookup_covers_http_vendors_and_excludes_muse() {
        for vendor in [
            crate::services::llm_gateway::GatewayVendor::Anthropic,
            crate::services::llm_gateway::GatewayVendor::OpenaiCodex,
            crate::services::llm_gateway::GatewayVendor::Gemini,
            crate::services::llm_gateway::GatewayVendor::GithubCopilot,
        ] {
            assert!(adapter_for(vendor).is_some());
        }
        assert!(adapter_for(crate::services::llm_gateway::GatewayVendor::Muse).is_none());
    }

    #[test]
    fn anthropic_and_copilot_status_matrix_matches_existing_http_semantics() {
        for adapter_name in ["anthropic", "copilot"] {
            assert_eq!(
                classify_default_status(401, None),
                FailureKind::Unauthorized,
                "{adapter_name}"
            );
            assert_eq!(
                classify_default_status(403, None),
                FailureKind::Rejected,
                "{adapter_name}"
            );
            assert_eq!(
                classify_default_status(408, None),
                FailureKind::Fatal,
                "{adapter_name}"
            );
            assert_eq!(
                classify_default_status(429, Some(30)),
                FailureKind::RateLimited {
                    retry_after_secs: Some(30)
                },
                "{adapter_name} with retry-after"
            );
            assert_eq!(
                classify_default_status(429, None),
                FailureKind::RateLimited {
                    retry_after_secs: None
                },
                "{adapter_name} without retry-after"
            );
            assert_eq!(
                classify_default_status(500, None),
                FailureKind::Transient,
                "{adapter_name}"
            );
            assert_eq!(
                classify_default_status(400, None),
                FailureKind::Rejected,
                "{adapter_name}"
            );
        }
    }

    #[test]
    fn codex_status_matrix_preserves_its_authentication_semantics() {
        assert_eq!(classify_codex_status(401, None), FailureKind::Unauthorized);
        assert_eq!(classify_codex_status(403, None), FailureKind::Unauthorized);
        assert_eq!(classify_codex_status(408, None), FailureKind::Fatal);
        assert_eq!(
            classify_codex_status(429, Some(30)),
            FailureKind::RateLimited {
                retry_after_secs: Some(30)
            }
        );
        assert_eq!(
            classify_codex_status(429, None),
            FailureKind::RateLimited {
                retry_after_secs: None
            }
        );
        assert_eq!(classify_codex_status(500, None), FailureKind::Transient);
        assert_eq!(classify_codex_status(400, None), FailureKind::Rejected);
    }

    #[test]
    fn gemini_403_remains_rejected_while_other_statuses_use_default_policy() {
        assert_eq!(classify_gemini_status(401, None), FailureKind::Unauthorized);
        assert_eq!(classify_gemini_status(403, None), FailureKind::Rejected);
        assert_eq!(classify_gemini_status(408, None), FailureKind::Fatal);
        assert_eq!(
            classify_gemini_status(429, Some(30)),
            FailureKind::RateLimited {
                retry_after_secs: Some(30)
            }
        );
        assert_eq!(
            classify_gemini_status(429, None),
            FailureKind::RateLimited {
                retry_after_secs: None
            }
        );
        assert_eq!(classify_gemini_status(500, None), FailureKind::Transient);
        assert_eq!(classify_gemini_status(400, None), FailureKind::Rejected);
    }
}
