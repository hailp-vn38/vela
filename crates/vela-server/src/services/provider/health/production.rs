use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use llm_gateway::{GatewayLeases, ModelRef, NoLease};
use serde_json::Value;

use crate::{
    database::{
        Database, DesiredProvider, credentials,
        providers::provider_by,
        secrets::{SecretRef, SecretResolver, SecretValue},
    },
    providers::{
        config_catalog::{ProviderOrigin, ProviderRef},
        registry::HealthProbe,
    },
    services::provider_runtime::{ProviderRuntimeManager, RuntimeState},
};

use super::{HealthSignalKind, ProbeOutcome, Prober};

pub(crate) struct ProductionProber {
    database: Option<Arc<Database>>,
    secret_resolver: Arc<dyn SecretResolver>,
    runtime_manager: Option<Arc<ProviderRuntimeManager>>,
    gateway: Arc<GatewayLeases>,
    client: reqwest::Client,
}

impl ProductionProber {
    pub(crate) fn new(
        database: Option<Arc<Database>>,
        secret_resolver: Arc<dyn SecretResolver>,
        runtime_manager: Option<Arc<ProviderRuntimeManager>>,
        gateway: Arc<GatewayLeases>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        Self {
            database,
            secret_resolver,
            runtime_manager,
            gateway,
            client,
        }
    }

    async fn probe_provider(&self, provider: &ProviderRef) -> ProbeOutcome {
        if provider.origin == ProviderOrigin::Gateway {
            return self.probe_gateway(provider).await;
        }
        let Some((desired, enabled)) = self.desired_provider(provider).await else {
            return ProbeOutcome::Unsupported {
                detail: Some("provider_configuration_unavailable".into()),
            };
        };
        if !enabled {
            return ProbeOutcome::Unsupported {
                detail: Some("provider_disabled".into()),
            };
        }
        let Ok(config) = serde_json::from_str::<Value>(&desired.config_json) else {
            return ProbeOutcome::Unsupported {
                detail: Some("invalid_probe_configuration".into()),
            };
        };
        let Some(registration) =
            crate::providers::compiled_provider_adapter_registry().registration(&desired.adapter)
        else {
            return ProbeOutcome::Unsupported {
                detail: Some("probe_unsupported".into()),
            };
        };
        match registration.health_probe {
            HealthProbe::None => ProbeOutcome::Unsupported {
                detail: Some("probe_unsupported".into()),
            },
            HealthProbe::LocalRuntime => self.probe_local_runtime(&desired),
            HealthProbe::Remote(probe) => {
                let credential = match self.resolve_credential(&desired) {
                    Ok(credential) => credential,
                    Err(()) => {
                        return ProbeOutcome::Unsupported {
                            detail: Some("credential_unavailable".into()),
                        };
                    }
                };
                let model = config.get("model").and_then(Value::as_str);
                let request = crate::providers::registry::HealthProbeRequest {
                    config: &config,
                    credential: credential.as_ref(),
                    client: &self.client,
                    model,
                };
                probe(request).await
            }
        }
    }

    /// A gateway ref names an `llm_gateway_models` row. Its probe reads the row, then asks the lease
    /// pool whether an account can serve it now. Whether the upstream answers is left to traffic.
    async fn probe_gateway(&self, provider: &ProviderRef) -> ProbeOutcome {
        let models = self.gateway.models();
        let row = match ModelRef::parse(&provider.key) {
            Ok(model) => models.get(&model).await.ok().flatten(),
            Err(_) => None,
        };
        let Some(row) = row else {
            return ProbeOutcome::Unsupported {
                detail: Some("provider_configuration_unavailable".into()),
            };
        };
        if !row.settings.enabled {
            return ProbeOutcome::Unsupported {
                detail: Some("provider_disabled".into()),
            };
        }
        match self.gateway.probe(&row.settings.model_ref.binding()) {
            Ok(()) => ProbeOutcome::Success {
                latency_ms: None,
                detail: Some("lease_available".into()),
            },
            Err(error) => ProbeOutcome::Failure {
                kind: gateway_lease_failure(error),
                latency_ms: None,
                detail: None,
            },
        }
    }

    async fn desired_provider(&self, provider: &ProviderRef) -> Option<(DesiredProvider, bool)> {
        match provider.origin {
            // Gateway refs are probed by `probe_gateway`; only database providers have a row here.
            ProviderOrigin::Gateway => None,
            ProviderOrigin::Database => {
                let database = self.database.as_ref()?;
                let row = provider_by(database, &provider.key).await.ok()?;
                let fallback =
                    crate::database::secrets::provider_secret_env(&row.key, &row.adapter);
                let secret_ref = credentials::reference(
                    &format!("provider:{}", row.key),
                    row.credential_json.as_deref(),
                    fallback,
                );
                Some((
                    DesiredProvider {
                        id: row.id,
                        key: row.key,
                        kind: row.kind,
                        adapter: row.adapter,
                        config_json: row.config_json,
                        secret_ref,
                        revision: row.revision,
                    },
                    row.enabled == 1,
                ))
            }
        }
    }

    fn resolve_credential(&self, desired: &DesiredProvider) -> Result<Option<SecretValue>, ()> {
        if let Some(reference) = desired.secret_ref.as_deref() {
            let reference = SecretRef::parse(reference.to_owned()).map_err(|_| ())?;
            return self
                .secret_resolver
                .resolve(&reference)
                .map(Some)
                .map_err(|_| ());
        }
        Ok(None)
    }

    fn probe_local_runtime(&self, desired: &DesiredProvider) -> ProbeOutcome {
        let Some(manager) = &self.runtime_manager else {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::RuntimeNotLoaded,
                latency_ms: None,
                detail: None,
            };
        };
        let inspection = manager.inspect(desired.id, desired.revision);
        runtime_state_outcome(inspection.desired_state)
    }
}

fn runtime_state_outcome(state: RuntimeState) -> ProbeOutcome {
    match state {
        RuntimeState::Ready => ProbeOutcome::Success {
            latency_ms: None,
            detail: None,
        },
        RuntimeState::Failed | RuntimeState::Quarantined => ProbeOutcome::Failure {
            kind: HealthSignalKind::RuntimeFailed,
            latency_ms: None,
            detail: None,
        },
        RuntimeState::Cold
        | RuntimeState::Queued
        | RuntimeState::Loading
        | RuntimeState::Draining => ProbeOutcome::Failure {
            kind: HealthSignalKind::RuntimeNotLoaded,
            latency_ms: None,
            detail: None,
        },
    }
}

/// A pool that cannot lease an account says why: cooling down is degraded, reauth is down, and no
/// account at all is unreachable.
fn gateway_lease_failure(error: NoLease) -> HealthSignalKind {
    match error {
        NoLease::CoolingDown { .. } => HealthSignalKind::RateLimited,
        NoLease::NeedsReauth => HealthSignalKind::Unauthorized,
        NoLease::Unavailable => HealthSignalKind::Unreachable,
    }
}

impl Prober for ProductionProber {
    fn probe<'a>(
        &'a self,
        provider: &'a ProviderRef,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + 'a>> {
        Box::pin(async move { self.probe_provider(provider).await })
    }
}

#[cfg(test)]
#[path = "production_tests.rs"]
mod tests;
