use super::{
    MaterializationTimings, MemoryProfile, PreparedRuntime, REMOTE_DEFAULT_BYTES, RuntimeError,
    RuntimeMaterializer, RuntimeResource,
};
use crate::{
    config::AppConfig,
    database::{DesiredProvider, secrets::SecretResolver},
    providers::{
        DatabaseRuntimeFailure, ProviderBuildContext, RuntimeCatalog,
        capacity::{CapacityKind, CapacityPlan},
    },
    workers::{ProviderRuntimeAdmission, WorkerSupervisor},
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// Cumulative materialization counters for one `FactoryMaterializer`. They expose how often native
/// state was actually rebuilt, which is the only reliable way to prove that a logical change (voice,
/// template, agent) did not rematerialize a shared physical runtime. Labels are fixed-cardinality.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FactoryDiagnostics {
    /// Native resources constructed by `build`.
    pub builds: u64,
    /// Materializations whose provider model files were ensured before building.
    pub asset_ensures: u64,
}

pub struct FactoryMaterializer {
    config: Arc<AppConfig>,
    secrets: Arc<dyn SecretResolver>,
    estimates: HashMap<String, u64>,
    supervisor: Arc<WorkerSupervisor>,
    // Execution binaries are immutable for the process lifetime, so each is hashed once at
    // construction. `None`/absent means the binary is unusable and its adapters refuse to load.
    onnx_fingerprint: Option<[u8; 32]>,
    extra_executable_fingerprints: HashMap<String, [u8; 32]>,
    llm_metering: Option<crate::providers::llm::metered::MeteringDeps>,
    provider_build_context: ProviderBuildContext,
    builds: AtomicU64,
    asset_ensures: AtomicU64,
}

/// Production bridge to the same installed-artifact factories used by deployment startup.
/// `estimates` are optional deployment-owned worst-case peaks per adapter, including every
/// physical plan that adapter may materialize, its configured workers, and warmup allocations.
/// An adapter without an entry falls back to its registered per-replica default. This counter
/// does not claim to enforce an OS memory limit.
impl FactoryMaterializer {
    /// Creates an isolated materializer for fixtures and offline benchmarks.
    /// Production startup should pass its application gateway with [`Self::new_with_context`].
    pub fn new(
        config: Arc<AppConfig>,
        secrets: Arc<dyn SecretResolver>,
        estimates: HashMap<String, u64>,
        supervisor: Arc<WorkerSupervisor>,
    ) -> Result<Self, RuntimeError> {
        Self::new_with_context(
            config,
            secrets,
            estimates,
            supervisor,
            ProviderBuildContext::isolated(),
        )
    }

    pub fn new_with_context(
        config: Arc<AppConfig>,
        secrets: Arc<dyn SecretResolver>,
        estimates: HashMap<String, u64>,
        supervisor: Arc<WorkerSupervisor>,
        provider_build_context: ProviderBuildContext,
    ) -> Result<Self, RuntimeError> {
        if estimates.len() > 64 || estimates.values().any(|bytes| *bytes == 0) {
            return Err(RuntimeError::Configuration);
        }
        // Hashing happens here so acquisition stays metadata-only. Which local adapters will be
        // used is unknown without a required estimate table, so every registered one is covered;
        // a missing binary only disables the adapters that need it.
        let onnx_fingerprint =
            execution_file_fingerprint(&config.runtime.onnx.library, 512 * 1024 * 1024)
                .inspect_err(|_| {
                    tracing::warn!(
                        library = %config.runtime.onnx.library.display(),
                        "ONNX runtime library unusable; local providers will not load"
                    );
                })
                .ok();
        let extra_executable_fingerprints = crate::providers::compiled_provider_adapter_registry()
            .local_adapters()
            .filter_map(|(adapter, local)| {
                let files = (local.extra_executables?)(&config.runtime);
                fingerprint_extra_executables(&files)
                    .ok()
                    .map(|fingerprint| (adapter.to_owned(), fingerprint))
            })
            .collect();
        Ok(Self {
            config,
            secrets,
            estimates,
            supervisor,
            onnx_fingerprint,
            extra_executable_fingerprints,
            llm_metering: None,
            provider_build_context,
            builds: AtomicU64::new(0),
            asset_ensures: AtomicU64::new(0),
        })
    }

    pub(crate) fn with_llm_metering(
        mut self,
        metering: crate::providers::llm::metered::MeteringDeps,
    ) -> Self {
        self.llm_metering = Some(metering);
        self
    }

    /// Cumulative materialization counters for this instance. Labels are fixed-cardinality.
    pub fn diagnostics(&self) -> FactoryDiagnostics {
        FactoryDiagnostics {
            builds: self.builds.load(Ordering::Relaxed),
            asset_ensures: self.asset_ensures.load(Ordering::Relaxed),
        }
    }
}
impl RuntimeMaterializer for FactoryMaterializer {
    fn resource_key(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<super::ResourceKey>, RuntimeError> {
        self.resource_key_for(snapshot)
    }

    /// Downloads whatever the provider is missing, then reports only what preparation established.
    /// Which files those are belongs to the provider's own asset manager, so this never matches on
    /// an adapter name.
    fn prepare_artifacts(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<PreparedRuntime>, RuntimeError> {
        if self.local_runtime_plan(snapshot)?.is_none() {
            return Ok(Some(PreparedRuntime::Remote));
        }
        let span = tracing::info_span!("provider_assets", provider_key = %snapshot.key);
        let _entered = span.enter();
        let ensure = match crate::providers::assets::prepare_models(&snapshot.adapter) {
            Ok(crate::providers::assets::ModelPreparation::Ready { duration }) => duration,
            Ok(crate::providers::assets::ModelPreparation::NotRequired) => {
                return Err(RuntimeError::Configuration);
            }
            Err(_) => return Err(RuntimeError::ArtifactsNotReady),
        };
        self.asset_ensures.fetch_add(1, Ordering::Relaxed);
        Ok(Some(PreparedRuntime::Local { ensure }))
    }

    fn memory_profile(&self, snapshot: &DesiredProvider) -> Result<MemoryProfile, RuntimeError> {
        // Local requests use exactly the deployment-owned execution settings that were
        // qualified. DB configuration cannot widen a model or thread envelope.
        let is_local = self.local_runtime_plan(snapshot)?.is_some();
        if is_local {
            let allowed = match snapshot.kind.as_str() {
                "speaker" => snapshot.adapter == "campplus_sherpa",
                "vad" => self
                    .config
                    .providers
                    .vad
                    .instances
                    .values()
                    .any(|instance| instance.adapter() == snapshot.adapter),
                "asr" => self
                    .config
                    .providers
                    .asr
                    .instances
                    .values()
                    .any(|instance| instance.adapter() == snapshot.adapter),
                "tts" => self
                    .config
                    .providers
                    .tts
                    .instances
                    .values()
                    .any(|instance| instance.adapter() == snapshot.adapter),
                _ => false,
            };
            if !allowed
                || !(1..=128).contains(&self.config.runtime.onnx.threads_for(&snapshot.adapter))
            {
                return Err(RuntimeError::Configuration);
            }
        }
        let configured_bytes = self.estimates.get(&snapshot.adapter).copied();
        if !is_local {
            return Ok(MemoryProfile {
                configured_bytes,
                fingerprint: None,
                default_bytes: REMOTE_DEFAULT_BYTES,
            });
        }
        let adapter = snapshot.adapter.as_str();
        let physical = self.physical_capacity(snapshot)?;
        let per_replica = crate::providers::local_default_peak_bytes_per_replica(adapter)
            .ok_or(RuntimeError::Configuration)?;
        let default_bytes = per_replica
            .checked_mul(physical as u64)
            .ok_or(RuntimeError::Configuration)?;
        let effective = self.effective_config(snapshot)?;
        let fingerprint = memory_fingerprint(&MemoryFingerprintInputs {
            adapter,
            model_identity: crate::providers::local_model_identity(adapter)
                .ok_or(RuntimeError::Configuration)?,
            asset_revision: crate::providers::local_asset_manager(adapter)
                .ok_or(RuntimeError::Configuration)?
                .revision(),
            // Without `preserve_model_selection` this is always the pinned model identity.
            model: effective.get("model").and_then(|model| model.as_str()),
            threads: self.config.runtime.onnx.threads_for(adapter),
            physical_capacity: physical,
            shared_pool_threads: crate::providers::local_uses_onnx_runtime(adapter)
                .then_some(self.config.runtime.onnx.shared_pool_threads)
                .flatten(),
        });
        Ok(MemoryProfile {
            configured_bytes,
            fingerprint: Some(fingerprint),
            default_bytes,
        })
    }
    fn logical_capacity(&self, snapshot: &DesiredProvider) -> Result<usize, RuntimeError> {
        let capacity = CapacityPlan::new(&self.config).logical(capacity_kind(snapshot)?);
        if capacity == 0 {
            return Err(RuntimeError::Configuration);
        }
        Ok(capacity)
    }
    fn physical_capacity(&self, snapshot: &DesiredProvider) -> Result<usize, RuntimeError> {
        let Some(plan) = self.local_runtime_plan(snapshot)? else {
            return self.logical_capacity(snapshot);
        };
        self.logical_capacity(snapshot)?;
        Ok(CapacityPlan::new(&self.config).physical(
            capacity_kind(snapshot)?,
            &snapshot.adapter,
            plan.physical_capacity(),
        ))
    }
    fn global_capacity(&self, snapshot: &DesiredProvider) -> Result<Option<usize>, RuntimeError> {
        Ok(Some(
            CapacityPlan::new(&self.config).global(capacity_kind(snapshot)?),
        ))
    }
    fn build(
        &self,
        snapshot: &DesiredProvider,
        prepared: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        let source = if snapshot.id == 0 {
            crate::providers::ProviderSource::Deployment
        } else {
            crate::providers::ProviderSource::Database
        };
        self.build_source(snapshot, prepared, quota, source, self.secrets.as_ref())
    }
    fn build_draft(
        &self,
        snapshot: &DesiredProvider,
        prepared: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        secrets: &dyn SecretResolver,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.build_source(
            snapshot,
            prepared,
            quota,
            crate::providers::ProviderSource::Draft,
            secrets,
        )
    }
}
impl FactoryMaterializer {
    fn build_source(
        &self,
        snapshot: &DesiredProvider,
        prepared: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        source: crate::providers::ProviderSource,
        secrets: &dyn SecretResolver,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        if source == crate::providers::ProviderSource::Deployment
            && crate::providers::deployment_provider_snapshot(
                &self.config,
                &snapshot.kind,
                &snapshot.key,
            )
            .map_err(|_| RuntimeError::Configuration)?
                != *snapshot
        {
            return Err(RuntimeError::Configuration);
        }
        // Preparation has already ensured the provider's files. `build` only resolves their paths,
        // so a materialization never downloads or re-verifies the same model twice.
        let mut timings = MaterializationTimings::default();
        if let Some(PreparedRuntime::Local { ensure }) = prepared {
            timings.artifact_prepare = ensure;
        }
        let resource_key = self.resource_key_for(snapshot)?;
        let physical_capacity = self.physical_capacity(snapshot)?;
        let contract_started = Instant::now();
        let runtime_context = crate::providers::ProviderMaterializationContext {
            build_context: &self.provider_build_context,
            metering: self.llm_metering.as_ref(),
        };
        let catalog = crate::providers::materialize_provider_from_artifacts(
            &self.config,
            snapshot,
            secrets,
            quota.clone(),
            physical_capacity,
            source,
            &runtime_context,
        )
        .map_err(|failure| match failure {
            DatabaseRuntimeFailure::Configuration => RuntimeError::Configuration,
            DatabaseRuntimeFailure::Quarantined => RuntimeError::Quarantined,
            DatabaseRuntimeFailure::Secret | DatabaseRuntimeFailure::Runtime => {
                RuntimeError::Unavailable
            }
        })?;
        timings.provider_contract = contract_started.elapsed();
        for runtime in catalog.asr.values() {
            self.supervisor.observe(runtime.supervised());
        }
        for runtime in catalog.vad.values() {
            self.supervisor.observe(runtime.runtime.supervised());
        }
        let registry = crate::providers::compiled_provider_adapter_registry();
        let capabilities = registry
            .tts(&snapshot.adapter)
            .and_then(|rules| rules.runtime_capabilities(&snapshot.config_json))
            .or_else(|| {
                registry
                    .get(&snapshot.adapter)
                    .and_then(|descriptor| serde_json::to_value(&descriptor.capabilities).ok())
            });
        let mut readiness = crate::workers::NativeReadiness::default();
        for resident in catalog.residents() {
            readiness.add(resident.readiness());
        }
        let health_flags = catalog
            .residents()
            .flat_map(|resident| resident.health_flags())
            .collect();
        self.builds.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            provider = %snapshot.adapter,
            "provider runtime materialized"
        );
        Ok(Arc::new(OwnedRuntimeResource {
            resource_key,
            physical_admission: quota,
            readiness,
            health_flags,
            catalog: Mutex::new(Some(catalog)),
            capabilities,
            timings,
        }))
    }
}
struct OwnedRuntimeResource {
    readiness: crate::workers::NativeReadiness,
    physical_admission: ProviderRuntimeAdmission,
    resource_key: Option<super::ResourceKey>,
    health_flags: Vec<Arc<std::sync::atomic::AtomicBool>>,
    catalog: Mutex<Option<RuntimeCatalog>>,
    capabilities: Option<serde_json::Value>,
    timings: MaterializationTimings,
}
impl RuntimeResource for OwnedRuntimeResource {
    fn resource_key(&self) -> Option<super::ResourceKey> {
        self.resource_key.clone()
    }
    fn physical_admission(&self) -> Option<ProviderRuntimeAdmission> {
        Some(self.physical_admission.clone())
    }
    fn readiness(&self) -> crate::workers::NativeReadiness {
        self.readiness
    }
    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        self.health_flags.clone()
    }
    fn capabilities(&self) -> Option<serde_json::Value> {
        self.capabilities.clone()
    }
    fn materialization_timings(&self) -> MaterializationTimings {
        self.timings
    }
    fn unload_ready(&self) -> bool {
        self.catalog
            .lock()
            .expect("runtime resource poisoned")
            .as_ref()
            .is_none_or(|resident| resident.unload_ready())
    }
    fn unload(&self) -> bool {
        let mut catalog = self.catalog.lock().expect("runtime resource poisoned");
        let Some(resident) = catalog.as_ref() else {
            return true;
        };
        if !resident.shutdown_acknowledged() {
            return false;
        }
        // Native provider graphs are destroyed before the manager receives acknowledgement
        // and returns its memory reservation. The manager registry lock is not held here.
        drop(catalog.take());
        true
    }
    fn runtimes_for(
        &self,
        snapshot: &DesiredProvider,
        quota: ProviderRuntimeAdmission,
    ) -> Option<RuntimeCatalog> {
        let resident = self.catalog.lock().expect("runtime resource poisoned");
        let resident = resident.as_ref()?;
        let mut view = RuntimeCatalog::default();
        if let Some(runtime) = resident.speaker.values().next() {
            view.speaker.insert(
                snapshot.key.clone(),
                Arc::new(runtime.logical_view(quota.clone())),
            );
        }
        if let Some(runtime) = resident.asr.values().next() {
            view.asr.insert(
                snapshot.key.clone(),
                Arc::new(runtime.logical_view(quota.clone())),
            );
        }
        if let Some(runtime) = resident.vad.values().next() {
            let mut runtime = runtime.clone();
            runtime.runtime = Arc::new(runtime.runtime.logical_view(quota.clone()));
            let (segmenter, pre_roll_samples) = vad_timing(snapshot)?;
            runtime.segmenter = segmenter;
            runtime.pre_roll_samples = pre_roll_samples;
            view.vad.insert(snapshot.key.clone(), runtime);
        }
        if let Some(runtime) = resident.tts.values().next() {
            let binding = tts_binding(snapshot)?;
            view.tts.insert(
                snapshot.key.clone(),
                Arc::new(runtime.logical_view(quota.clone(), binding)),
            );
        }
        if let Some(runtime) = resident.llm.values().next() {
            view.llm
                .insert(snapshot.key.clone(), Arc::new(runtime.logical_view(quota)));
        }
        Some(view)
    }
    fn runtimes(&self) -> Option<RuntimeCatalog> {
        self.catalog
            .lock()
            .expect("runtime resource poisoned")
            .clone()
    }
}

fn tts_binding(snapshot: &DesiredProvider) -> Option<crate::providers::TtsSelection> {
    crate::providers::compiled_provider_adapter_registry()
        .tts(&snapshot.adapter)?
        .binding(&snapshot.config_json)
}

fn vad_timing(snapshot: &DesiredProvider) -> Option<(crate::audio::VadSegmenterConfig, u64)> {
    crate::providers::compiled_provider_adapter_registry()
        .vad_factory(&snapshot.adapter)
        .ok()?
        .logical_timing(&snapshot.config_json)
}

impl FactoryMaterializer {
    fn local_runtime_plan(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<super::LocalRuntimePlan>, RuntimeError> {
        let Some(adapter) = crate::providers::local_runtime_adapter(&snapshot.adapter) else {
            return Ok(None);
        };
        let effective = self.effective_config(snapshot)?;
        adapter
            .physical_plan(effective)
            .map(Some)
            .map_err(|_| RuntimeError::Configuration)
    }

    fn effective_config(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<serde_json::Value, RuntimeError> {
        let raw = if snapshot.id == 0 {
            snapshot.config_json.clone()
        } else {
            crate::database::provider_config::validate_raw(&snapshot.adapter, &snapshot.config_json)
                .map_err(|_| RuntimeError::Configuration)?
        };
        let value = serde_json::from_str(&raw).map_err(|_| RuntimeError::Configuration)?;
        crate::providers::effective_local_config(&snapshot.adapter, value, &self.config.runtime)
            .map_err(|_| RuntimeError::Configuration)
    }
    /// Physical identity of the runtime this provider would build.
    ///
    /// Derived from the adapter's pinned model revision and its execution settings, never from
    /// hashing model files: two deployments on the same revision share a runtime, and a revision
    /// bump produces a different key without anything having to read the model.
    fn resource_key_for(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<super::ResourceKey>, RuntimeError> {
        // Authenticated clients are isolated until the resolver provides credential generations.
        if snapshot.secret_ref.is_some() {
            return Ok(None);
        }
        let Some(plan) = self.local_runtime_plan(snapshot)? else {
            return Ok(None);
        };
        let revision = crate::providers::local_asset_manager(&snapshot.adapter)
            .ok_or(RuntimeError::Configuration)?
            .revision();
        // Execution binaries are immutable for the lifetime of this process, so their identities
        // were captured once at construction. Re-hashing them per build would read the same
        // unchanged bytes again; replacing a runtime binary requires a server restart.
        let onnx = self.onnx_fingerprint.ok_or(RuntimeError::Configuration)?;
        let g2p = if plan.requires_kokoro_g2p() {
            Some(
                *self
                    .extra_executable_fingerprints
                    .get(&snapshot.adapter)
                    .ok_or(RuntimeError::Configuration)?,
            )
        } else {
            None
        };
        let threads = usize::try_from(self.config.runtime.onnx.threads_for(&snapshot.adapter))
            .map_err(|_| RuntimeError::Configuration)?;
        let capacity = self.logical_capacity(snapshot)?;
        plan.resource_key(revision, onnx, g2p, threads, capacity)
            .map(Some)
            .map_err(|_| RuntimeError::Configuration)
    }
}

/// Everything that changes what a local provider costs in memory. Holds no path or secret.
pub(super) struct MemoryFingerprintInputs<'a> {
    pub adapter: &'a str,
    pub model_identity: &'a str,
    pub asset_revision: &'a str,
    pub model: Option<&'a str>,
    pub threads: i32,
    pub physical_capacity: usize,
    pub shared_pool_threads: Option<usize>,
}

pub(super) fn memory_fingerprint(inputs: &MemoryFingerprintInputs<'_>) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    // Each field carries a presence tag so `None` and `Some("")` hash differently.
    let mut field = |value: Option<&str>| {
        let Some(value) = value else {
            digest.update([0u8]);
            return;
        };
        digest.update([1u8]);
        digest.update((value.len() as u64).to_le_bytes());
        digest.update(value.as_bytes());
    };
    field(Some(inputs.adapter));
    field(Some(inputs.model_identity));
    field(Some(inputs.asset_revision));
    field(inputs.model);
    field(Some(&inputs.threads.to_string()));
    field(Some(&inputs.physical_capacity.to_string()));
    field(
        inputs
            .shared_pool_threads
            .map(|threads| threads.to_string())
            .as_deref(),
    );
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn capacity_kind(snapshot: &DesiredProvider) -> Result<CapacityKind, RuntimeError> {
    CapacityKind::parse(&snapshot.kind).ok_or(RuntimeError::Configuration)
}

fn execution_file_fingerprint(
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<[u8; 32], RuntimeError> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let metadata = std::fs::metadata(path).map_err(|_| RuntimeError::Configuration)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > max_bytes {
        return Err(RuntimeError::Configuration);
    }
    let mut file = std::fs::File::open(path).map_err(|_| RuntimeError::Configuration)?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| RuntimeError::Configuration)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

fn fingerprint_extra_executables(paths: &[std::path::PathBuf]) -> Result<[u8; 32], RuntimeError> {
    use sha2::{Digest, Sha256};
    if paths.is_empty() {
        return Err(RuntimeError::Configuration);
    }
    let mut digest = Sha256::new();
    for path in paths {
        digest.update(execution_file_fingerprint(path, 2 * 1024 * 1024)?);
    }
    Ok(digest.finalize().into())
}

#[cfg(test)]
mod tests;
