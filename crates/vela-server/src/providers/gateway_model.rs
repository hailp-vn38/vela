//! The runtime of one `llm_gateway_models` row. The Inference API acquires it through the provider
//! runtime manager, like every other LLM runtime, under the key `gateway:<model ref>`. A row has no
//! `providers` entry, so its snapshot is built from the row. Its revision fingerprints the row's
//! key and settings, so an edit materializes a fresh runtime.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use crate::{
    config::{AppConfig, defaults::default_llm_timeout_ms},
    database::DesiredProvider,
    providers::{
        LlmProvider, RuntimeCatalog,
        capacity::{CapacityKind, CapacityPlan},
        config_catalog::ProviderRef,
        database_loader::{DatabaseRuntimeFailure, ProviderMaterializationContext},
        gateway_llm::GatewayLlmProvider,
        gateway_model_config::GatewayModelConfig,
        llm::{
            metered::meter_llm,
            timeout::{CustomLimits, TimeoutProfile, resolve},
        },
        loader::LoadedProviders,
    },
    workers::{LlmRuntime, ProviderRuntimeAdmission},
};
use ::llm_gateway::{GatewayModel, ModelRef};
use orchestrator::RequestLimits;

/// The adapter name of a gateway model's snapshot. It is not a `providers` adapter.
pub(crate) const GATEWAY_MODEL_ADAPTER: &str = "gateway";

/// The prefix of every gateway model's provider ref.
pub(crate) const GATEWAY_PREFIX: &str = "gateway:";

/// The provider key of a model: `gateway:<canonical model ref>`.
pub(crate) fn gateway_model_key(model: &ModelRef) -> String {
    format!("{GATEWAY_PREFIX}{model}")
}

/// The model ref a `gateway:<model ref>` key names. `None` for any other key.
pub(crate) fn parse_gateway_key(key: &str) -> Option<ModelRef> {
    ModelRef::parse(key.strip_prefix(GATEWAY_PREFIX)?).ok()
}

/// The call config of a row. The facade reads limits and generation defaults from the row on each
/// call, so only the timeouts and tags are set here.
pub(crate) fn gateway_model_config(row: &GatewayModel) -> GatewayModelConfig {
    let settings = &row.settings;
    GatewayModelConfig {
        binding: settings.model_ref.binding(),
        model: settings.model_ref.model().to_owned(),
        base_url: None,
        timeout_ms: default_llm_timeout_ms(),
        timeout_profile: settings
            .timeout_profile
            .as_deref()
            .and_then(TimeoutProfile::parse),
        first_byte_ms: settings.first_byte_ms.map(u64::from),
        idle_ms: settings.idle_ms.map(u64::from),
        max_total_ms: settings.max_total_ms.map(u64::from),
        max_tokens: settings.max_tokens,
        context_limit_tokens: settings.context_limit_tokens,
        reasoning_effort: settings.reasoning_effort.clone(),
        temperature_percent: settings.temperature_percent,
        tags: Some(settings.tags.clone()),
    }
}

/// The desired-provider snapshot of a row, as the runtime manager keys it. The revision is a
/// fingerprint of the row's settings, so an edit gets a fresh runtime.
pub(crate) fn gateway_model_snapshot(row: &GatewayModel) -> DesiredProvider {
    let key = gateway_model_key(&row.settings.model_ref);
    let config_json = serde_json::to_string(&gateway_model_config(row)).unwrap_or_default();
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    config_json.hash(&mut hasher);
    DesiredProvider {
        id: row.id,
        key,
        kind: "llm".to_owned(),
        adapter: GATEWAY_MODEL_ADAPTER.to_owned(),
        config_json,
        secret_ref: None,
        revision: i64::try_from(hasher.finish() >> 1).unwrap_or(1).max(1),
    }
}

/// Voice never waits longer than this for one round, whatever the row allows (spec story 3).
const VOICE_MAX_TOTAL: Duration = Duration::from_secs(60);

/// The limits of a Voice turn on a row (ADR 0132, Q5). The row may only tighten the Interactive
/// profile's `first_byte` and `idle`, and `max_total` is capped by both the row's `timeout_ms`
/// and `VOICE_MAX_TOTAL`.
fn voice_limits(config: &GatewayModelConfig) -> RequestLimits {
    let row = config.resolved_limits();
    let cap = resolve(
        Some(TimeoutProfile::Interactive),
        CustomLimits::default(),
        0,
    );
    RequestLimits {
        first_byte: row.first_byte.min(cap.first_byte),
        idle: row.idle.min(cap.idle),
        max_total: row
            .max_total
            .min(Duration::from_millis(config.timeout_ms))
            .min(VOICE_MAX_TOTAL),
        fast_retries: row.fast_retries,
    }
}

/// Builds the LLM runtime of a gateway snapshot, admitted like the other LLM runtimes, under the
/// snapshot's key.
pub(crate) fn materialize_gateway_model(
    snapshot: &DesiredProvider,
    quota: ProviderRuntimeAdmission,
    runtime: &ProviderMaterializationContext<'_>,
) -> Result<RuntimeCatalog, DatabaseRuntimeFailure> {
    let model_ref =
        parse_gateway_key(&snapshot.key).ok_or(DatabaseRuntimeFailure::Configuration)?;
    let config: GatewayModelConfig = serde_json::from_str(&snapshot.config_json)
        .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
    let provider = GatewayLlmProvider::new(&model_ref, &config, runtime.build_context)
        .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
    let provider: Arc<dyn LlmProvider> = Arc::new(provider);
    let provider = match runtime.metering {
        Some(deps) => {
            let provider_ref = ProviderRef::parse(&snapshot.key, Some("llm"))
                .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
            meter_llm(provider, provider_ref, None, model_ref.model(), deps)
        }
        None => provider,
    };
    let mut catalog = RuntimeCatalog::default();
    catalog.llm.insert(
        snapshot.key.clone(),
        Arc::new(LlmRuntime::new_with_limits(
            provider,
            quota,
            voice_limits(&config),
        )),
    );
    Ok(catalog)
}

/// Startup without the runtime manager: builds the runtime of every enabled row into `loaded`,
/// through `materialize_gateway_model`, so a ref gets the same runtime in both startup modes. A
/// row that does not build is left out.
pub(crate) fn materialize_gateway_models(
    rows: &[GatewayModel],
    config: &AppConfig,
    runtime: &ProviderMaterializationContext<'_>,
    loaded: &mut LoadedProviders,
) {
    for row in rows.iter().filter(|row| row.settings.enabled) {
        let admission = CapacityPlan::new(config).admission(CapacityKind::Llm);
        let Ok(catalog) =
            materialize_gateway_model(&gateway_model_snapshot(row), admission, runtime)
        else {
            continue;
        };
        for (key, llm) in catalog.llm {
            loaded.providers.llm.insert(key.clone(), llm.provider());
            loaded.runtimes.llm.insert(key, llm);
        }
    }
}

#[cfg(test)]
#[path = "gateway_model_tests.rs"]
mod tests;
