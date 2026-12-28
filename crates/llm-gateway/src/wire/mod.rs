mod anthropic;
mod codex;
mod codex_bootstrap;
mod codex_request;
mod codex_schema;
mod gemini;
mod gemini_identity;
mod gemini_prompt;
mod http;
mod openai;
mod session;
#[cfg(test)]
mod tests;

use llm_types::{LlmEventStream, LlmOutput, LlmRequest};

use crate::{AttemptFailure, FailureKind, GatewayLease, GatewayVendor, gateway::CallOptions};

pub use http::{CallDetailSink, drain_next_sse_line, new_call_detail_sink, take_call_detail};

pub(crate) struct WireCtx<'a> {
    pub http: &'a reqwest::Client,
    pub endpoint: &'a str,
    pub lease: &'a GatewayLease,
    pub cfg: &'a CallOptions,
    pub detail_sink: &'a CallDetailSink,
    pub strict_completion: bool,
    /// No other account of the binding is left for this call to move to.
    pub last_account: bool,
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

/// Selects the adapter for a vendor; the provider calls this once when it is built.
pub(crate) fn adapter_for(vendor: GatewayVendor) -> &'static dyn WireAdapter {
    match vendor {
        GatewayVendor::Anthropic => &ANTHROPIC,
        GatewayVendor::OpenaiCodex => &CODEX,
        GatewayVendor::Gemini => &GEMINI,
        GatewayVendor::GithubCopilot => &COPILOT,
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
        let result = anthropic::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
            ctx.strict_completion,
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
        let result = anthropic::execute_vision(ctx, prompt, image, mime).await;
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
        let result = codex::open_sse_stream(ctx, request).await;
        with_detail(result, ctx.detail_sink)
    }

    async fn vision(
        &self,
        ctx: &WireCtx<'_>,
        prompt: &str,
        image: &[u8],
        mime: &str,
    ) -> Result<LlmOutput, AttemptFailure> {
        let result = codex::execute_vision(ctx, prompt, image, mime).await;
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
        let result = gemini::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
            ctx.strict_completion,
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
        let result = gemini::execute_vision(ctx, prompt, image, mime).await;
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
        let result = openai::open_sse_stream(
            ctx.http,
            ctx.endpoint,
            ctx.lease,
            ctx.cfg,
            request,
            ctx.detail_sink,
            ctx.strict_completion,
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
        let result = openai::execute_vision(ctx, prompt, image, mime).await;
        with_detail(result, ctx.detail_sink)
    }
}

pub(crate) fn classify_default_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    match status {
        401 | 403 => FailureKind::Unauthorized,
        408 => FailureKind::Fatal,
        429 => FailureKind::RateLimited { retry_after_secs },
        500..=599 => FailureKind::Transient,
        100..=499 => FailureKind::Rejected,
        _ => FailureKind::Fatal,
    }
}

pub(crate) fn classify_codex_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    classify_default_status(status, retry_after_secs)
}

pub(crate) fn classify_gemini_status(status: u16, retry_after_secs: Option<u64>) -> FailureKind {
    match status {
        403 => FailureKind::Rejected,
        _ => classify_default_status(status, retry_after_secs),
    }
}
