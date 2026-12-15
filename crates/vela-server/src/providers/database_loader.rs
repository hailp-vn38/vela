//! Materializes database desired-provider rows during startup.  This module deliberately has no
//! WebSocket dependency: session admission can only resolve the immutable catalog it produces.

use std::{collections::HashMap, sync::Arc, time::Duration};

use serde_json::Value;

use crate::{
    config::{
        AppConfig, AsrInstanceConfig, LlmInstanceConfig, TtsInstanceConfig, VadInstanceConfig,
    },
    database::{
        DesiredProvider, ProviderLoadPlan, ProviderLoadRequirement, provider_config,
        secrets::{SecretRef, SecretResolver},
    },
    providers::{
        LlmProvider, LoadedVad, ProviderCatalog, RuntimeCatalog, TtsSelection,
        capacity::{CapacityKind, CapacityPlan, WorkerPool},
        compiled_provider_adapter_registry,
        config_catalog::ProviderRef,
        llm::metered::{MeteringDeps, meter_llm},
        loader::LoadedProviders,
        loader::vad_timing,
    },
    workers::{
        AsrWorkerRuntime, LlmRuntime, ProviderRuntimeAdmission, TtsWorkerRuntime, VadWorkerRuntime,
        WorkerRuntimeConfig,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseRuntimeStatus {
    NotLoaded,
    Unavailable,
    Loaded,
}

/// Coarse, redactable reason retained for Provider Load Plan policy and diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseRuntimeFailure {
    Configuration,
    Secret,
    Runtime,
    Quarantined,
}

impl From<()> for DatabaseRuntimeFailure {
    fn from(_: ()) -> Self {
        Self::Runtime
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRuntimeState {
    pub provider_id: i64,
    pub desired_revision: i64,
    pub status: DatabaseRuntimeStatus,
    pub failure: Option<DatabaseRuntimeFailure>,
}

/// Startup snapshot of DB-backed runtime outcomes.  A state is never changed after creation;
/// Admin mutations compare their desired revision against this snapshot instead of hot-reloading.
pub struct DatabaseMaterialization {
    pub loaded: LoadedProviders,
    states: HashMap<String, DatabaseRuntimeState>,
}

#[derive(Clone, Default)]
pub struct DatabaseRuntimeSnapshot {
    states: HashMap<String, DatabaseRuntimeState>,
}

impl DatabaseMaterialization {
    pub(crate) fn take_loaded(&mut self) -> LoadedProviders {
        std::mem::replace(&mut self.loaded, empty_loaded())
    }

    pub fn snapshot(&self) -> DatabaseRuntimeSnapshot {
        DatabaseRuntimeSnapshot {
            states: self.states.clone(),
        }
    }
    pub fn runtime_state(&self, key: &str, desired_revision: i64) -> DatabaseRuntimeState {
        self.states
            .get(key)
            .cloned()
            .unwrap_or(DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: DatabaseRuntimeStatus::NotLoaded,
                failure: None,
            })
    }
}

impl DatabaseRuntimeSnapshot {
    pub fn from_states(states: impl IntoIterator<Item = (String, DatabaseRuntimeState)>) -> Self {
        Self {
            states: states.into_iter().collect(),
        }
    }

    pub fn runtime_state(&self, key: &str, desired_revision: i64) -> DatabaseRuntimeState {
        self.states
            .get(key)
            .cloned()
            .unwrap_or(DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: DatabaseRuntimeStatus::NotLoaded,
                failure: None,
            })
    }
}

/// A required database provider could not become Loaded Runtime, so startup must fail before the
/// listener binds.  Only the provider key and the coarse failure class survive for telemetry.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("required provider `{provider_key}` is unavailable")]
pub struct RequiredProviderUnavailable {
    pub provider_key: String,
    pub failure: DatabaseRuntimeFailure,
}

/// Applies the startup Provider Load Plan to the enabled desired rows.
///
/// Required rows must materialize or startup fails.  Optional rows are still attempted so a
/// non-default Template can become a switch candidate, and their failure only excludes that
/// candidate.  Unbound rows are validated but never resolve a secret or build a runtime.
pub fn materialize_database_providers(
    config: &AppConfig,
    rows: Vec<DesiredProvider>,
    plan: &ProviderLoadPlan,
    secrets: &dyn SecretResolver,
) -> Result<DatabaseMaterialization, RequiredProviderUnavailable> {
    materialize_database_providers_with_context_and_metering(
        config,
        rows,
        plan,
        secrets,
        &crate::providers::factory::ProviderBuildContext::isolated(),
        None,
    )
}

pub(crate) fn materialize_database_providers_with_context_and_metering(
    config: &AppConfig,
    rows: Vec<DesiredProvider>,
    plan: &ProviderLoadPlan,
    secrets: &dyn SecretResolver,
    build_context: &crate::providers::factory::ProviderBuildContext,
    metering: Option<&MeteringDeps>,
) -> Result<DatabaseMaterialization, RequiredProviderUnavailable> {
    let mut loaded = empty_loaded();
    let mut states = HashMap::with_capacity(rows.len());
    for row in rows {
        let requirement = plan.requirement(&row.key);
        let state = load_one(
            config,
            &row,
            requirement,
            secrets,
            &mut loaded,
            build_context,
            metering,
        );
        if requirement == ProviderLoadRequirement::Required
            && let Some(failure) = state.failure
        {
            return Err(RequiredProviderUnavailable {
                provider_key: row.key.clone(),
                failure,
            });
        }
        states.insert(row.key.clone(), state);
    }
    Ok(DatabaseMaterialization { loaded, states })
}

fn load_one(
    config: &AppConfig,
    row: &DesiredProvider,
    requirement: ProviderLoadRequirement,
    secrets: &dyn SecretResolver,
    loaded: &mut LoadedProviders,
    build_context: &crate::providers::factory::ProviderBuildContext,
    metering: Option<&MeteringDeps>,
) -> DatabaseRuntimeState {
    // An unbound provider is still configuration-validated, so Admin inspection is honest, but it
    // must not cost a secret resolution or a model build for a session that cannot use it.
    let (status, outcome) = match requirement {
        ProviderLoadRequirement::Unbound => (
            DatabaseRuntimeStatus::NotLoaded,
            desired_value(row, ProviderSource::Database).map(|_| ()),
        ),
        ProviderLoadRequirement::Required | ProviderLoadRequirement::Optional => (
            DatabaseRuntimeStatus::Loaded,
            materialize_one(
                config,
                row,
                secrets,
                loaded,
                MaterializeCapacity::default(),
                build_context,
                metering,
            ),
        ),
    };
    match outcome {
        Ok(()) => DatabaseRuntimeState {
            provider_id: row.id,
            desired_revision: row.revision,
            status,
            failure: None,
        },
        Err(failure) => DatabaseRuntimeState {
            provider_id: row.id,
            desired_revision: row.revision,
            status: DatabaseRuntimeStatus::Unavailable,
            failure: Some(failure),
        },
    }
}

impl DatabaseMaterialization {
    pub(crate) fn mark_unavailable(&mut self, key: &str, failure: DatabaseRuntimeFailure) {
        if let Some(state) = self.states.get_mut(key) {
            state.status = DatabaseRuntimeStatus::Unavailable;
            state.failure = Some(failure);
        }
    }
}

fn empty_loaded() -> LoadedProviders {
    LoadedProviders {
        providers: ProviderCatalog {
            vad: HashMap::new(),
            asr: HashMap::new(),
            llm: HashMap::new(),
            tts: HashMap::new(),
        },
        runtimes: RuntimeCatalog {
            speaker: HashMap::new(),
            vad: HashMap::new(),
            asr: HashMap::new(),
            llm: HashMap::new(),
            tts: HashMap::new(),
        },
    }
}

/// Builds exactly one owned desired version using the same factories as startup.
/// The caller owns bounded blocking execution, memory reservation and publication.
/// Admission uses installed artifacts only: missing artifacts must be prepared explicitly.
pub fn materialize_provider(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
) -> Result<RuntimeCatalog, DatabaseRuntimeFailure> {
    // Speaker runtimes are built only through the runtime manager.
    let kind = match CapacityKind::parse(&row.kind) {
        Some(CapacityKind::Speaker) | None => return Err(DatabaseRuntimeFailure::Configuration),
        Some(kind) => kind,
    };
    let plan = CapacityPlan::new(config);
    if plan.logical(kind) == 0 {
        return Err(DatabaseRuntimeFailure::Configuration);
    }
    materialize_provider_with_admission(config, row, secrets, plan.admission(kind))
}

pub fn materialize_provider_with_admission(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
    quota: ProviderRuntimeAdmission,
) -> Result<RuntimeCatalog, DatabaseRuntimeFailure> {
    materialize_provider_with_context_and_admission(
        config,
        row,
        secrets,
        quota,
        &crate::providers::factory::ProviderBuildContext::isolated(),
    )
}

pub(crate) fn materialize_provider_with_context_and_admission(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
    quota: ProviderRuntimeAdmission,
    build_context: &crate::providers::factory::ProviderBuildContext,
) -> Result<RuntimeCatalog, DatabaseRuntimeFailure> {
    for worker in [
        vad_worker_config(config, None),
        asr_worker_config(config, None),
        tts_worker_config(config, None),
    ] {
        worker
            .validate()
            .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
    }
    let mut loaded = empty_loaded();
    materialize_one(
        config,
        row,
        secrets,
        &mut loaded,
        MaterializeCapacity {
            quota: Some(quota),
            physical: None,
        },
        build_context,
        None,
    )?;
    Ok(loaded.runtimes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderSource {
    Database,
    Deployment,
    Draft,
}

pub(crate) struct ProviderMaterializationContext<'a> {
    pub build_context: &'a crate::providers::factory::ProviderBuildContext,
    pub metering: Option<&'a MeteringDeps>,
}

pub(crate) fn materialize_provider_from_artifacts(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
    quota: ProviderRuntimeAdmission,
    physical_capacity: usize,
    source: ProviderSource,
    runtime: &ProviderMaterializationContext<'_>,
) -> Result<RuntimeCatalog, DatabaseRuntimeFailure> {
    if row.adapter == crate::providers::gateway_model::GATEWAY_MODEL_ADAPTER {
        return crate::providers::gateway_model::materialize_gateway_model(row, quota, runtime);
    }
    let mut loaded = empty_loaded();
    materialize_one_from_source(
        config,
        row,
        secrets,
        &mut loaded,
        MaterializeCapacity {
            quota: Some(quota),
            physical: Some(physical_capacity),
        },
        source,
        runtime,
    )?;
    Ok(loaded.runtimes)
}

/// Adds the runtime of each `gateway:<model ref>` catalog entry, so background, knowledge and
/// voice lookups resolve the ref. A gateway model is a `llm_gateway_models` row rather than a
/// `providers` row, so its metering carries no provider id.
pub(crate) fn materialize_gateway_entries(
    entries: &[crate::services::task_flow::ResolvedLlmProvider],
    config: &AppConfig,
    build_context: &crate::providers::factory::ProviderBuildContext,
    metering: Option<&MeteringDeps>,
    loaded: &mut LoadedProviders,
) {
    for entry in entries.iter().filter(|entry| entry.gateway_model.is_some()) {
        let Ok(provider_ref) = ProviderRef::parse(&entry.provider_ref, Some("llm")) else {
            continue;
        };
        let Ok(provider) = entry.to_llm_provider_with_context(build_context) else {
            continue;
        };
        let provider: Arc<dyn LlmProvider> = Arc::from(provider);
        let provider = match metering {
            Some(deps) => meter_llm(provider, provider_ref, None, entry.model.as_str(), deps),
            None => provider,
        };
        let admission = CapacityPlan::new(config).admission(CapacityKind::Llm);
        loaded.runtimes.llm.insert(
            entry.provider_ref.clone(),
            Arc::new(LlmRuntime::new_with_admission(
                Arc::clone(&provider),
                admission,
                Duration::from_millis(entry.timeout_ms),
            )),
        );
        loaded
            .providers
            .llm
            .insert(entry.provider_ref.clone(), provider);
    }
}

fn materialize_one(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
    loaded: &mut LoadedProviders,
    capacity: MaterializeCapacity,
    build_context: &crate::providers::factory::ProviderBuildContext,
    metering: Option<&MeteringDeps>,
) -> Result<(), DatabaseRuntimeFailure> {
    let source = if row.id == 0 {
        ProviderSource::Deployment
    } else {
        ProviderSource::Database
    };
    materialize_one_from_source(
        config,
        row,
        secrets,
        loaded,
        capacity,
        source,
        &ProviderMaterializationContext {
            build_context,
            metering,
        },
    )
}

/// Admission view and physical width a materialized runtime is built against.
#[derive(Clone, Default)]
struct MaterializeCapacity {
    quota: Option<ProviderRuntimeAdmission>,
    physical: Option<usize>,
}

fn materialize_one_from_source(
    config: &AppConfig,
    row: &DesiredProvider,
    secrets: &dyn SecretResolver,
    loaded: &mut LoadedProviders,
    capacity: MaterializeCapacity,
    source: ProviderSource,
    runtime: &ProviderMaterializationContext<'_>,
) -> Result<(), DatabaseRuntimeFailure> {
    let ProviderMaterializationContext {
        build_context,
        metering,
    } = runtime;
    let MaterializeCapacity { quota, physical } = capacity;
    let mut value = super::factory_support::effective_local_config(
        &row.adapter,
        desired_value(row, source)?,
        &config.runtime,
    )
    .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
    let uses_gateway_binding =
        super::llm::gateway::delegates_credentials_to_gateway(&row.adapter, &value);
    if row.adapter == "llm_gateway" && row.secret_ref.is_some() {
        return Err(DatabaseRuntimeFailure::Configuration);
    }
    let secret = match (&row.secret_ref, uses_gateway_binding) {
        (_, true) | (None, false) => None,
        (Some(reference), false) => Some(
            secrets
                .resolve(
                    &SecretRef::parse(reference.clone())
                        .map_err(|_| DatabaseRuntimeFailure::Secret)?,
                )
                .map_err(|_| DatabaseRuntimeFailure::Secret)?,
        ),
    };
    let registry = compiled_provider_adapter_registry();
    match row.kind.as_str() {
        "speaker" => {
            reject_secret(row, secret.as_ref())?;
            let speaker_config: crate::config::CampPlusConfig =
                serde_json::from_str(&row.config_json)
                    .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
            if !speaker_config.valid() {
                return Err(DatabaseRuntimeFailure::Configuration);
            }
            let provider = super::speaker::factory::factory(&row.adapter)
                .and_then(|factory| factory.build(&config.runtime))
                .map_err(|_| DatabaseRuntimeFailure::Runtime)?;
            let runtime = super::speaker::SpeakerRuntime::new(
                provider,
                quota.unwrap_or_else(|| CapacityPlan::new(config).admission(CapacityKind::Speaker)),
            )
            .map_err(|_| DatabaseRuntimeFailure::Runtime)?;
            loaded
                .runtimes
                .speaker
                .insert(row.key.clone(), Arc::new(runtime));
        }
        "vad" => {
            reject_secret(row, secret.as_ref())?;
            let instance: VadInstanceConfig = if source == ProviderSource::Deployment {
                config
                    .providers
                    .vad
                    .instances
                    .get(&row.key)
                    .cloned()
                    .ok_or(())?
            } else {
                typed_instance(&mut value, &row.adapter, None)?
            };
            let factory = registry.vad_factory(instance.adapter()).map_err(|_| ())?;
            let provider = factory.build(&instance, &config.runtime).map_err(|_| ())?;
            let (segmenter, pre_roll_samples) = vad_timing(&instance);
            loaded.runtimes.vad.insert(
                row.key.clone(),
                LoadedVad {
                    runtime: Arc::new(
                        VadWorkerRuntime::retained_with_admission(
                            Arc::clone(&provider),
                            vad_worker_config(config, physical),
                            quota.unwrap_or_else(|| {
                                CapacityPlan::new(config).admission(CapacityKind::Vad)
                            }),
                        )
                        .map_err(|_| DatabaseRuntimeFailure::Runtime)?,
                    ),
                    segmenter,
                    pre_roll_samples,
                },
            );
            loaded.providers.vad.insert(row.key.clone(), provider);
        }
        "asr" => {
            reject_secret(row, secret.as_ref())?;
            let instance: AsrInstanceConfig = typed_instance(&mut value, &row.adapter, None)?;
            let factory = registry.asr_factory(instance.adapter()).map_err(|_| ())?;
            let samples = usize::try_from(config.audio.max_utterance_ms)
                .map_err(|_| ())?
                .checked_mul(16)
                .ok_or(())?;
            let provider = factory
                .build(&instance, &config.runtime, samples)
                .map_err(|_| ())?;
            loaded.runtimes.asr.insert(
                row.key.clone(),
                Arc::new(
                    AsrWorkerRuntime::retained_with_admission(
                        Arc::clone(&provider),
                        asr_worker_config(config, physical),
                        quota.unwrap_or_else(|| {
                            CapacityPlan::new(config).admission(CapacityKind::Asr)
                        }),
                    )
                    .map_err(|_| ())?,
                ),
            );
            loaded.providers.asr.insert(row.key.clone(), provider);
        }
        "llm" => {
            let instance: LlmInstanceConfig = if source == ProviderSource::Deployment {
                config
                    .providers
                    .llm
                    .instances
                    .get(&row.key)
                    .cloned()
                    .ok_or(())?
            } else {
                typed_instance(
                    &mut value,
                    &row.adapter,
                    secret.as_ref().map(|value| value.expose()),
                )?
            };
            let timeout = Duration::from_millis(instance.timeout_ms());
            let provider = registry
                .llm_factory(instance.adapter())
                .map_err(|_| ())?
                .build(&instance, build_context)
                .map_err(|_| ())?;
            let provider = match metering {
                Some(deps) => {
                    let ref_key = if source == ProviderSource::Deployment {
                        format!("config:llm:{}", row.key)
                    } else {
                        row.key.clone()
                    };
                    let provider_ref = ProviderRef::parse(&ref_key, Some("llm"))
                        .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
                    let provider_id = (source == ProviderSource::Database).then_some(row.id);
                    meter_llm(
                        provider,
                        provider_ref,
                        provider_id,
                        llm_instance_model(&instance),
                        deps,
                    )
                }
                None => provider,
            };
            loaded.runtimes.llm.insert(
                row.key.clone(),
                Arc::new(LlmRuntime::new_with_admission(
                    Arc::clone(&provider),
                    quota.unwrap_or_else(|| CapacityPlan::new(config).admission(CapacityKind::Llm)),
                    timeout,
                )),
            );
            loaded.providers.llm.insert(row.key.clone(), provider);
        }
        "tts" => {
            let instance = if source == ProviderSource::Deployment {
                config
                    .providers
                    .tts
                    .instances
                    .get(&row.key)
                    .cloned()
                    .ok_or(())?
            } else {
                typed_tts_instance(&mut value, &row.adapter, secret.as_ref())?
            };
            let factory = registry.tts_factory(instance.adapter()).map_err(|_| ())?;
            let provider = factory.build(&instance, &config.runtime).map_err(|_| ())?;
            loaded.runtimes.tts.insert(
                row.key.clone(),
                Arc::new(
                    TtsWorkerRuntime::retained_with_admission_and_binding(
                        Arc::clone(&provider),
                        tts_worker_config(config, physical),
                        quota.unwrap_or_else(|| {
                            CapacityPlan::new(config).admission(CapacityKind::Tts)
                        }),
                        tts_binding(&instance),
                    )
                    .map_err(|error| {
                        if matches!(error, crate::workers::TtsWorkerError::Quarantined) {
                            DatabaseRuntimeFailure::Quarantined
                        } else {
                            DatabaseRuntimeFailure::Runtime
                        }
                    })?,
                ),
            );
            loaded.providers.tts.insert(row.key.clone(), provider);
        }
        _ => return Err(DatabaseRuntimeFailure::Configuration),
    }
    Ok(())
}

fn tts_binding(instance: &TtsInstanceConfig) -> TtsSelection {
    match instance {
        TtsInstanceConfig::ZeroTtsOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::Vieneu(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::EdgeTts(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::ChillAudioTaskTts(config) => match config.effective_language() {
            Some(language) => TtsSelection::Voice {
                voice: config.voice.clone(),
                language: language.to_owned(),
            },
            None => TtsSelection::Default,
        },
        TtsInstanceConfig::KokoroViLiteOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::VifastttsOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        _ => TtsSelection::Default,
    }
}

fn llm_instance_model(instance: &LlmInstanceConfig) -> &str {
    match instance {
        LlmInstanceConfig::Openai(config) => &config.model,
        LlmInstanceConfig::OpenCodeFree(config) => &config.model,
        LlmInstanceConfig::LlmGateway(config) => &config.model,
        #[cfg(feature = "qualification-providers")]
        LlmInstanceConfig::QualificationLlm(_) => "qualification",
    }
}

fn desired_value(
    row: &DesiredProvider,
    source: ProviderSource,
) -> Result<Value, DatabaseRuntimeFailure> {
    if !crate::providers::compiled_provider_adapter_registry()
        .get(&row.adapter)
        .is_some_and(|descriptor| descriptor.provider_type.as_str() == row.kind)
    {
        return Err(DatabaseRuntimeFailure::Configuration);
    }
    if source == ProviderSource::Deployment {
        if row.config_json.len() > provider_config::MAX_PROVIDER_CONFIG_BYTES {
            return Err(DatabaseRuntimeFailure::Configuration);
        }
        return serde_json::from_str(&row.config_json)
            .map_err(|_| DatabaseRuntimeFailure::Configuration);
    }
    let raw = provider_config::validate_raw(&row.adapter, &row.config_json)
        .map_err(|_| DatabaseRuntimeFailure::Configuration)?;
    serde_json::from_str(&raw).map_err(|_| DatabaseRuntimeFailure::Configuration)
}

fn typed_instance<T: serde::de::DeserializeOwned>(
    value: &mut Value,
    adapter: &str,
    secret: Option<&str>,
) -> Result<T, ()> {
    let object = value.as_object_mut().ok_or(())?;
    object.insert("adapter".into(), Value::String(adapter.into()));
    if let Some(secret) = secret {
        object.insert("api_key".into(), Value::String(secret.into()));
    }
    serde_json::from_value(value.clone()).map_err(|_| ())
}

fn typed_tts_instance(
    value: &mut Value,
    adapter: &str,
    secret: Option<&crate::database::secrets::SecretValue>,
) -> Result<TtsInstanceConfig, ()> {
    let mut instance: TtsInstanceConfig = typed_instance(value, adapter, None)?;
    if let Some(secret) = secret
        && !instance.apply_credential(secret.expose())
    {
        return Err(());
    }
    Ok(instance)
}

fn reject_secret(
    row: &DesiredProvider,
    secret: Option<&crate::database::secrets::SecretValue>,
) -> Result<(), ()> {
    if row.secret_ref.is_some() || secret.is_some() {
        Err(())
    } else {
        Ok(())
    }
}

fn vad_worker_config(config: &AppConfig, physical: Option<usize>) -> WorkerRuntimeConfig {
    CapacityPlan::new(config).worker(WorkerPool::Vad, physical)
}
fn asr_worker_config(config: &AppConfig, physical: Option<usize>) -> WorkerRuntimeConfig {
    CapacityPlan::new(config).worker(WorkerPool::Asr, physical)
}
/// Pool width for one physical TTS runtime. A resolved physical width keeps one ONNX session set per
/// replica; generic TTS concurrency still bounds work through admission, not through session count.
fn tts_worker_config(config: &AppConfig, physical: Option<usize>) -> WorkerRuntimeConfig {
    CapacityPlan::new(config).worker(WorkerPool::Tts, physical)
}

#[cfg(test)]
#[path = "database_loader_gateway_tests.rs"]
mod gateway_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::secrets::{EnvSecretResolver, SecretValue};

    #[test]
    fn chillaudio_tts_materialization_maps_the_secret_reference_to_its_runtime_token() {
        let mut value = serde_json::json!({
            "ws_url": "wss://tts.example.test/socket",
            "voice": "BV421_vivn_streaming"
        });
        let secret = SecretValue::new("runtime-token".into());
        let instance = typed_tts_instance(&mut value, "chillaudio_ws", Some(&secret)).unwrap();
        let TtsInstanceConfig::ChillAudioWs(config) = instance else {
            panic!("expected ChillAudio runtime configuration");
        };
        assert_eq!(config.token.expose(), "runtime-token");
    }

    fn config() -> AppConfig {
        toml::from_str(
            r#"
            [server]
            bind = "127.0.0.1:0"
            public_ws_url = "ws://127.0.0.1:0/voice/v1/"

            [provider_defaults]
            vad = "vad"
            asr = "asr"
            llm = "llm"
            tts = "tts"
            "#,
        )
        .unwrap()
    }

    fn row(config_json: &str, secret_ref: Option<&str>) -> DesiredProvider {
        DesiredProvider {
            id: 7,
            key: "db-llm".into(),
            kind: "llm".into(),
            adapter: "openai".into(),
            config_json: config_json.into(),
            secret_ref: secret_ref.map(str::to_owned),
            revision: 3,
        }
    }

    fn gateway_row(config_json: &str) -> DesiredProvider {
        DesiredProvider {
            id: 8,
            key: "db-gateway".into(),
            kind: "llm".into(),
            adapter: "llm_gateway".into(),
            config_json: config_json.into(),
            secret_ref: None,
            revision: 1,
        }
    }

    fn plan(requirement: ProviderLoadRequirement) -> ProviderLoadPlan {
        let key = "db-llm".to_owned();
        match requirement {
            ProviderLoadRequirement::Required => ProviderLoadPlan::new([key], []),
            ProviderLoadRequirement::Optional => ProviderLoadPlan::new([], [key]),
            ProviderLoadRequirement::Unbound => ProviderLoadPlan::default(),
        }
    }

    fn valid_config() -> &'static str {
        r#"{"base_url":"https://example.test/v1","model":"x"}"#
    }

    #[test]
    fn optional_and_unbound_failures_stay_unavailable_without_loading_a_runtime() {
        let invalid = materialize_database_providers(
            &config(),
            vec![row(r#"{"model":"x","unexpected":true}"#, None)],
            &plan(ProviderLoadRequirement::Optional),
            &EnvSecretResolver,
        )
        .expect("an optional provider never blocks startup");
        assert_eq!(
            invalid.runtime_state("db-llm", 3).status,
            DatabaseRuntimeStatus::Unavailable
        );
        assert_eq!(
            invalid.runtime_state("db-llm", 3).failure,
            Some(DatabaseRuntimeFailure::Configuration)
        );

        let unavailable_secret = materialize_database_providers(
            &config(),
            vec![row(valid_config(), Some("VELA_TEST_MISSING_SECRET"))],
            &plan(ProviderLoadRequirement::Optional),
            &EnvSecretResolver,
        )
        .expect("an optional provider never blocks startup");
        assert_eq!(
            unavailable_secret.runtime_state("db-llm", 3).status,
            DatabaseRuntimeStatus::Unavailable
        );
        assert_eq!(
            unavailable_secret.runtime_state("db-llm", 3).failure,
            Some(DatabaseRuntimeFailure::Secret)
        );
        assert!(
            !unavailable_secret
                .loaded
                .runtimes
                .llm
                .contains_key("db-llm")
        );
    }

    #[test]
    fn a_required_failure_reports_the_coarse_reason_and_blocks_startup() {
        let Err(error) = materialize_database_providers(
            &config(),
            vec![row(valid_config(), Some("VELA_TEST_MISSING_SECRET"))],
            &plan(ProviderLoadRequirement::Required),
            &EnvSecretResolver,
        ) else {
            panic!("a required provider must block startup");
        };
        assert_eq!(error.provider_key, "db-llm");
        assert_eq!(error.failure, DatabaseRuntimeFailure::Secret);
    }

    #[test]
    fn an_unbound_provider_never_resolves_a_secret_or_builds_a_runtime() {
        let materialization = materialize_database_providers(
            &config(),
            vec![row(valid_config(), Some("VELA_TEST_MISSING_SECRET"))],
            &plan(ProviderLoadRequirement::Unbound),
            &EnvSecretResolver,
        )
        .expect("unbound configuration never blocks boot");
        assert_eq!(
            materialization.runtime_state("db-llm", 3).status,
            DatabaseRuntimeStatus::NotLoaded
        );
        assert!(
            !materialization.loaded.runtimes.llm.contains_key("db-llm"),
            "an unbound provider must not build a runtime"
        );
    }

    #[test]
    fn an_unbound_provider_with_invalid_config_is_unavailable_without_blocking_boot() {
        let materialization = materialize_database_providers(
            &config(),
            vec![row(r#"{"model":"x","unexpected":true}"#, None)],
            &plan(ProviderLoadRequirement::Unbound),
            &EnvSecretResolver,
        )
        .expect("unbound configuration never blocks boot");
        assert_eq!(
            materialization.runtime_state("db-llm", 3).status,
            DatabaseRuntimeStatus::Unavailable
        );
        assert_eq!(
            materialization.runtime_state("db-llm", 3).failure,
            Some(DatabaseRuntimeFailure::Configuration)
        );
    }

    #[test]
    fn database_loader_normalizes_persisted_legacy_gateway_endpoint_to_vendor_default() {
        let row = gateway_row(
            r#"{"gateway_binding":"pool:openai_codex","model":"gpt-5.3-codex","base_url":"https://api.openai.com/v1"}"#,
        );
        let materialization = materialize_database_providers(
            &config(),
            vec![row.clone()],
            &ProviderLoadPlan::new([row.key.clone()], []),
            &EnvSecretResolver,
        )
        .expect("a persisted legacy gateway endpoint remains loadable");
        assert_eq!(
            materialization.runtime_state(&row.key, row.revision).status,
            DatabaseRuntimeStatus::Loaded
        );

        // The loader's canonical database path clears the old OpenAI endpoint, so calls resolve
        // the selected lease vendor's current default endpoint.
        let normalized = desired_value(&row, ProviderSource::Database)
            .expect("stored config passes through gateway normalization");
        let gateway: crate::providers::llm::LlmGatewayConfig =
            serde_json::from_value(normalized).expect("normalized Gateway config");
        assert_eq!(gateway.base_url, None);
        assert_eq!(
            gateway.endpoint_for(crate::services::llm_gateway::GatewayVendor::OpenaiCodex),
            crate::services::llm_gateway::GatewayVendor::OpenaiCodex.default_base_url()
        );
    }
}
