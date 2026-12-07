use std::sync::Arc;

use orchestrator::GatewayError;

use crate::{
    providers::{
        config_catalog::ProviderRef,
        llm::{TokenUsage, UsageSource, metered::LlmOutcomeObserver},
    },
    services::{
        llm_usage::{LlmUsageLedger, UsageEntry, UsageOutcome},
        provider::health::{HealthSignal, HealthSignalKind},
    },
};

pub(super) struct CallFailure {
    pub(super) error: GatewayError,
    pub(super) health: Option<HealthSignalKind>,
    pub(super) detail: Option<String>,
}

impl CallFailure {
    pub(super) fn new(
        error: GatewayError,
        health: Option<HealthSignalKind>,
        detail: Option<String>,
    ) -> Self {
        Self {
            error,
            health,
            detail,
        }
    }

    pub(super) fn protocol(detail: &'static str) -> Self {
        Self::new(
            GatewayError::Protocol,
            Some(HealthSignalKind::UpstreamError),
            Some(detail.to_owned()),
        )
    }

    pub(super) fn timeout(error: GatewayError) -> Self {
        Self::new(error, Some(HealthSignalKind::Timeout), None)
    }
}

pub(super) struct Observers {
    pub(super) usage: Option<Arc<LlmUsageLedger>>,
    pub(super) health: Option<Arc<dyn LlmOutcomeObserver>>,
}

impl Observers {
    pub(super) fn success(&self, provider: &str, model: &str, usage: Option<TokenUsage>) {
        self.record(provider, model, UsageOutcome::Success(usage));
        self.observe(provider, HealthSignal::success(None));
    }

    pub(super) fn failure(&self, provider: &str, model: &str, failure: &CallFailure) {
        if !matches!(
            failure.error,
            GatewayError::Cancelled | GatewayError::NotConfigured
        ) {
            self.record(provider, model, UsageOutcome::Failed);
        }
        if let Some(kind) = failure.health {
            self.observe(provider, HealthSignal::failure(kind, None));
        }
    }

    fn record(&self, provider: &str, model: &str, outcome: UsageOutcome) {
        if let Some(ledger) = &self.usage {
            ledger.record(UsageEntry {
                provider_key: provider.to_owned(),
                provider_id: None,
                model: model.to_owned(),
                source: UsageSource::Job,
                outcome,
            });
        }
    }

    fn observe(&self, provider: &str, signal: HealthSignal) {
        if let (Some(observer), Ok(provider)) = (&self.health, ProviderRef::parse(provider, None)) {
            observer.observe(&provider, signal);
        }
    }
}
