use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use serde_json::Value;

use crate::{
    config::AppConfig,
    database::{
        Database, DesiredProvider, credentials,
        providers::provider_by,
        secrets::{SecretRef, SecretResolver, SecretValue},
    },
    providers::{
        config_catalog::{ProviderOrigin, ProviderRef},
        registry::HealthProbe,
    },
    services::{
        llm_gateway::{GatewayBinding, GatewayLeases},
        provider_runtime::{
            ProviderIdentity, ProviderRuntimeManager, ProviderVersion, RuntimeState,
        },
    },
};

use super::{HealthSignalKind, ProbeOutcome, Prober};

pub(crate) struct ProductionProber {
    config: Arc<AppConfig>,
    database: Option<Arc<Database>>,
    secret_resolver: Arc<dyn SecretResolver>,
    gateway: Arc<GatewayLeases>,
    runtime_manager: Option<Arc<ProviderRuntimeManager>>,
    client: reqwest::Client,
}

impl ProductionProber {
    pub(crate) fn new(
        config: Arc<AppConfig>,
        database: Option<Arc<Database>>,
        secret_resolver: Arc<dyn SecretResolver>,
        gateway: Arc<GatewayLeases>,
        runtime_manager: Option<Arc<ProviderRuntimeManager>>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        Self {
            config,
            database,
            secret_resolver,
            gateway,
            runtime_manager,
            client,
        }
    }

    async fn probe_provider(&self, provider: &ProviderRef) -> ProbeOutcome {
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
            HealthProbe::LocalRuntime => self.probe_local_runtime(provider, &desired),
            HealthProbe::LlmGatewayPool => self.probe_gateway(&config),
            HealthProbe::Remote(probe) => {
                let credential = match self.resolve_credential(provider, &desired) {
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

    async fn desired_provider(&self, provider: &ProviderRef) -> Option<(DesiredProvider, bool)> {
        match provider.origin {
            ProviderOrigin::Config => provider
                .snapshot(&self.config)
                .ok()
                .map(|snapshot| (snapshot, true)),
            // A gateway ref names a catalog row, not a provider row that can be inspected.
            ProviderOrigin::Gateway => None,
            ProviderOrigin::Database => {
                let database = self.database.as_ref()?;
                let row = provider_by(database, &provider.key).await.ok()?;
                let fallback = crate::database::secrets::provider_secret_env_for_config(
                    &row.key,
                    &row.adapter,
                    &row.config_json,
                );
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

    fn resolve_credential(
        &self,
        provider: &ProviderRef,
        desired: &DesiredProvider,
    ) -> Result<Option<SecretValue>, ()> {
        if let Some(reference) = desired.secret_ref.as_deref() {
            let reference = SecretRef::parse(reference.to_owned()).map_err(|_| ())?;
            return self
                .secret_resolver
                .resolve(&reference)
                .map(Some)
                .map_err(|_| ());
        }
        if provider.origin == ProviderOrigin::Config
            && desired.adapter == "openai"
            && let Some(crate::config::LlmInstanceConfig::Openai(instance)) =
                self.config.providers.llm.instances.get(&provider.key)
            && !instance.api_key.expose().is_empty()
        {
            return Ok(Some(SecretValue::new(instance.api_key.expose().to_owned())));
        }
        Ok(None)
    }

    fn probe_local_runtime(
        &self,
        provider: &ProviderRef,
        desired: &DesiredProvider,
    ) -> ProbeOutcome {
        let Some(manager) = &self.runtime_manager else {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::RuntimeNotLoaded,
                latency_ms: None,
                detail: None,
            };
        };
        let inspection = match provider.origin {
            ProviderOrigin::Database => manager.inspect(desired.id, desired.revision),
            ProviderOrigin::Config => manager.inspect_version(&ProviderVersion {
                identity: ProviderIdentity::Deployment {
                    kind: provider.kind.clone(),
                    key: provider.key.clone(),
                },
                revision: desired.revision,
            }),
            ProviderOrigin::Gateway => return ProbeOutcome::Unsupported { detail: None },
        };
        runtime_state_outcome(inspection.desired_state)
    }

    fn probe_gateway(&self, config: &Value) -> ProbeOutcome {
        let Some(binding) = config
            .get("gateway_binding")
            .cloned()
            .and_then(|value| serde_json::from_value::<GatewayBinding>(value).ok())
        else {
            return ProbeOutcome::Unsupported {
                detail: Some("invalid_gateway_binding".into()),
            };
        };
        match self.gateway.probe(&binding) {
            Ok(()) => ProbeOutcome::Success {
                latency_ms: Some(0),
                detail: None,
            },
            Err(error) => ProbeOutcome::Failure {
                kind: gateway_lease_failure_kind(&error),
                latency_ms: Some(0),
                detail: None,
            },
        }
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

#[cfg(test)]
fn gateway_failure_kind(error: &crate::services::llm_gateway::GatewayError) -> HealthSignalKind {
    match error {
        crate::services::llm_gateway::GatewayError::AccountReauthRequired
        | crate::services::llm_gateway::GatewayError::CredentialInvalid => {
            HealthSignalKind::Unauthorized
        }
        crate::services::llm_gateway::GatewayError::AccountCoolingDown => {
            HealthSignalKind::RateLimited
        }
        _ => HealthSignalKind::UpstreamError,
    }
}

fn gateway_lease_failure_kind(error: &crate::services::llm_gateway::NoLease) -> HealthSignalKind {
    match error {
        crate::services::llm_gateway::NoLease::NeedsReauth => HealthSignalKind::Unauthorized,
        crate::services::llm_gateway::NoLease::CoolingDown => HealthSignalKind::RateLimited,
        crate::services::llm_gateway::NoLease::Unavailable => HealthSignalKind::UpstreamError,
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
