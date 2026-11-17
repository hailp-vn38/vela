//! LLM usage and outcome observation at the provider materialization seam.

use std::{sync::Arc, time::Instant};

use futures_util::{StreamExt, stream};

use crate::{
    providers::{
        LlmCapabilityTag,
        config_catalog::ProviderRef,
        llm::{
            AgentTaskProvider, DurableMediaProvider, LlmError, LlmEvent, LlmEventStream,
            LlmOperation, LlmOutput, LlmProvider, LlmRequest, TokenUsage,
        },
    },
    services::{
        llm_usage::{LlmUsageLedger, UsageEntry, UsageOutcome},
        provider::health::{HealthSignal, HealthSignalKind},
    },
};

/// Optional bridge to Provider Health. Ticket 06 supplies the application-owned implementation.
pub(crate) trait LlmOutcomeObserver: Send + Sync {
    fn observe(&self, provider: &ProviderRef, signal: HealthSignal);
}

impl<F> LlmOutcomeObserver for F
where
    F: Fn(&ProviderRef, HealthSignal) + Send + Sync,
{
    fn observe(&self, provider: &ProviderRef, signal: HealthSignal) {
        self(provider, signal);
    }
}

#[derive(Clone)]
pub(crate) struct MeteringDeps {
    pub ledger: Arc<LlmUsageLedger>,
    pub observer: Option<Arc<dyn LlmOutcomeObserver>>,
}

impl MeteringDeps {
    pub(crate) fn new(ledger: Arc<LlmUsageLedger>) -> Self {
        Self {
            ledger,
            observer: None,
        }
    }

    pub(crate) fn with_observer(
        ledger: Arc<LlmUsageLedger>,
        observer: Arc<dyn LlmOutcomeObserver>,
    ) -> Self {
        Self {
            ledger,
            observer: Some(observer),
        }
    }
}

/// Decorates one materialized LLM so call sites share the same usage and outcome boundary.
pub(crate) struct MeteredLlm {
    inner: Arc<dyn LlmProvider>,
    provider: ProviderRef,
    provider_id: Option<i64>,
    model: Arc<str>,
    deps: MeteringDeps,
}

impl MeteredLlm {
    pub(crate) fn new(
        inner: Arc<dyn LlmProvider>,
        provider: ProviderRef,
        provider_id: Option<i64>,
        model: impl Into<Arc<str>>,
        deps: MeteringDeps,
    ) -> Self {
        Self {
            inner,
            provider,
            provider_id,
            model: model.into(),
            deps,
        }
    }

    fn record(&self, source: crate::providers::llm::UsageSource, outcome: UsageOutcome) {
        self.deps.ledger.record(UsageEntry {
            provider_key: self.provider.public_key(),
            provider_id: self.provider_id,
            model: self.model.to_string(),
            source,
            outcome,
        });
    }

    fn observe(&self, signal: HealthSignal) {
        if let Some(observer) = &self.deps.observer {
            observer.observe(&self.provider, signal);
        }
    }

    fn success(
        &self,
        source: crate::providers::llm::UsageSource,
        usage: Option<TokenUsage>,
        started: Instant,
    ) {
        self.record(source, UsageOutcome::Success(usage));
        self.observe(HealthSignal::success(Some(elapsed_millis(started))));
    }

    /// Non-streaming calls have no usage channel, so only the request is counted.
    fn success_unmetered(&self, source: crate::providers::llm::UsageSource, started: Instant) {
        self.record(source, UsageOutcome::Unmetered);
        self.observe(HealthSignal::success(Some(elapsed_millis(started))));
    }

    fn failure(&self, source: crate::providers::llm::UsageSource, error: &LlmError) {
        self.record(source, UsageOutcome::Failed);
        if let Some(kind) = classify(error) {
            self.observe(HealthSignal::failure(kind, None));
        }
    }
}

/// Wraps a materialized Provider Adapter with process-local usage and health dependencies.
pub(crate) fn meter_llm(
    provider: Arc<dyn LlmProvider>,
    provider_ref: ProviderRef,
    provider_id: Option<i64>,
    model: impl Into<Arc<str>>,
    deps: &MeteringDeps,
) -> Arc<dyn LlmProvider> {
    Arc::new(MeteredLlm::new(
        provider,
        provider_ref,
        provider_id,
        model,
        deps.clone(),
    ))
}

/// Maps only provider-health signals; request and ambiguous outcomes do not change health.
pub(crate) fn classify(error: &LlmError) -> Option<HealthSignalKind> {
    match error {
        LlmError::Unauthorized => Some(HealthSignalKind::Unauthorized),
        LlmError::RateLimited { .. } => Some(HealthSignalKind::RateLimited),
        LlmError::Transient => Some(HealthSignalKind::UpstreamError),
        LlmError::Timeout => Some(HealthSignalKind::Timeout),
        LlmError::Failed => Some(HealthSignalKind::Unreachable),
        LlmError::Rejected | LlmError::UnsupportedCapability(_) | LlmError::ToolOutcomeUnknown => {
            None
        }
    }
}

fn elapsed_millis(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

#[async_trait::async_trait]
impl LlmProvider for MeteredLlm {
    fn agent_task(&self) -> Option<&dyn AgentTaskProvider> {
        self.inner.agent_task()
    }

    fn durable_media(&self) -> Option<&dyn DurableMediaProvider> {
        self.inner.durable_media()
    }

    fn supports_tools(&self) -> bool {
        self.inner.supports_tools()
    }

    fn adapter(&self) -> &'static str {
        self.inner.adapter()
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        self.inner.capability_tags()
    }

    fn supports_tag(&self, tag: LlmCapabilityTag) -> bool {
        self.inner.supports_tag(tag)
    }

    fn ensure_tag(&self, tag: LlmCapabilityTag) -> Result<(), LlmError> {
        self.inner.ensure_tag(tag)
    }

    fn complete(&self, request: &LlmRequest) -> Result<String, LlmError> {
        let started = Instant::now();
        match self.inner.complete(request) {
            Ok(output) => {
                self.success_unmetered(request.usage_source, started);
                Ok(output)
            }
            Err(error) => {
                self.failure(request.usage_source, &error);
                Err(error)
            }
        }
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        let started = Instant::now();
        let upstream = match self.inner.stream(request.clone()).await {
            Ok(stream) => stream,
            Err(error) => {
                self.failure(request.usage_source, &error);
                return Err(error);
            }
        };
        let this = self.clone_for_stream();
        let source = request.usage_source;
        let wrapped = stream::unfold(
            MeteredStreamState {
                upstream,
                this,
                source,
                started,
                usage: None,
                terminal: false,
            },
            |mut state| async move {
                if state.terminal {
                    return None;
                }
                match state.upstream.next().await {
                    Some(Ok(event)) => {
                        match &event {
                            LlmEvent::Usage(usage) if state.usage.is_none() => {
                                state.usage = Some(usage.clone());
                            }
                            LlmEvent::Finished => {
                                state
                                    .this
                                    .success(state.source, state.usage.take(), state.started);
                                state.terminal = true;
                            }
                            _ => {}
                        }
                        Some((Ok(event), state))
                    }
                    Some(Err(error)) => {
                        state.this.failure(state.source, &error);
                        state.terminal = true;
                        Some((Err(error), state))
                    }
                    None => {
                        state
                            .this
                            .success(state.source, state.usage.take(), state.started);
                        state.terminal = true;
                        None
                    }
                }
            },
        );
        Ok(Box::pin(wrapped))
    }

    async fn invoke(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        let LlmOperation::Chat { request, .. } = &operation else {
            return self.inner.invoke(operation).await;
        };
        let source = request.usage_source;
        let started = Instant::now();
        match self.inner.invoke(operation).await {
            Ok(output) => {
                self.success_unmetered(source, started);
                Ok(output)
            }
            Err(error) => {
                self.failure(source, &error);
                Err(error)
            }
        }
    }

    async fn execute_operation(&self, operation: LlmOperation) -> Result<LlmOutput, LlmError> {
        self.inner.execute_operation(operation).await
    }
}

impl MeteredLlm {
    fn clone_for_stream(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            provider: self.provider.clone(),
            provider_id: self.provider_id,
            model: Arc::clone(&self.model),
            deps: self.deps.clone(),
        }
    }
}

impl Drop for MeteredStreamState {
    /// A consumer that abandons the stream (barge-in, cancellation) still counts the request
    /// and any usage already received. Cancellation says nothing about provider health.
    fn drop(&mut self) {
        if self.terminal {
            return;
        }
        let outcome = match self.usage.take() {
            Some(usage) => UsageOutcome::Success(Some(usage)),
            None => UsageOutcome::Unmetered,
        };
        self.this.record(self.source, outcome);
    }
}

struct MeteredStreamState {
    upstream: LlmEventStream,
    this: MeteredLlm,
    source: crate::providers::llm::UsageSource,
    started: Instant,
    usage: Option<TokenUsage>,
    terminal: bool,
}

#[cfg(test)]
#[path = "metered_tests.rs"]
mod tests;
