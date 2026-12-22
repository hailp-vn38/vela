use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use vela_server::session::PilotAdmission;
pub use vela_server::{
    database::DesiredProvider,
    lifecycle::AdmissionGate,
    services::provider_runtime::{
        PreparedRuntime, ProviderRuntimeManager, ProviderVersion, RuntimeError, RuntimeLimits,
        RuntimeMaterializer, RuntimeResource,
    },
};

pub struct Resource;
impl RuntimeResource for Resource {
    fn unload(&self) -> bool {
        true
    }
}

pub struct Builder(pub Arc<AtomicUsize>);
impl RuntimeMaterializer for Builder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(Resource))
    }
}

pub fn snapshot(revision: i64) -> DesiredProvider {
    DesiredProvider {
        id: 1,
        key: "llm".into(),
        kind: "llm".into(),
        adapter: "openai".into(),
        config_json: "{}".into(),
        secret_ref: None,
        revision,
    }
}

pub fn manager(count: Arc<AtomicUsize>) -> Arc<ProviderRuntimeManager> {
    manager_with_pilot(count, PilotAdmission::new(false))
}

fn manager_with_pilot(
    count: Arc<AtomicUsize>,
    pilot: PilotAdmission,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::with_estimate_store(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 4,
            max_waiters: 16,
            max_resident_bytes: Some(40),
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 1000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 1000,
        },
        Arc::new(Builder(count)),
        AdmissionGate::open(),
        Arc::new(vela_server::services::provider::runtime::FixedMemoryProbe::large()),
        Arc::new(vela_server::services::provider_runtime::MemoryEstimateStore::default()),
        pilot,
    )
    .unwrap()
}

pub struct BlockingBuilder {
    pub entered: tokio::sync::mpsc::UnboundedSender<()>,
    pub release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}
impl RuntimeMaterializer for BlockingBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(40),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        Ok(Arc::new(Resource))
    }
}

pub struct FailureBuilder(pub Arc<AtomicUsize>, pub RuntimeError);
impl RuntimeMaterializer for FailureBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(self.1)
    }
}

pub fn failure_manager(
    count: Arc<AtomicUsize>,
    failure: RuntimeError,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 1,
            max_waiters: 2,
            max_resident_bytes: Some(20),
            max_resources: 2,
            max_version_entries: 2,
            admission_timeout_ms: 1000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 1000,
        },
        Arc::new(FailureBuilder(count, failure)),
        AdmissionGate::open(),
        Arc::new(vela_server::services::provider::runtime::FixedMemoryProbe::large()),
    )
    .unwrap()
}

pub struct QuotaBuilder(pub std::sync::Mutex<Vec<vela_server::workers::ProviderRuntimeAdmission>>);
impl RuntimeMaterializer for QuotaBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        quota: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.0.lock().unwrap().push(quota);
        Ok(Arc::new(Resource))
    }
}

pub struct DrainingResource {
    pub entered: tokio::sync::mpsc::UnboundedSender<()>,
    pub release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}
impl RuntimeResource for DrainingResource {
    fn unload(&self) -> bool {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        true
    }
}

pub struct DrainingBuilder(pub Arc<DrainingResource>);
impl RuntimeMaterializer for DrainingBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok(self.0.clone())
    }
}

pub struct HealthResource(pub Arc<std::sync::atomic::AtomicBool>);
impl RuntimeResource for HealthResource {
    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        vec![self.0.clone()]
    }
    fn unload(&self) -> bool {
        true
    }
}

pub struct HealthBuilder(pub Arc<std::sync::atomic::AtomicBool>);
impl RuntimeMaterializer for HealthBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok(Arc::new(HealthResource(self.0.clone())))
    }
}

pub struct SharedBuilder(pub Arc<AtomicUsize>);
impl RuntimeMaterializer for SharedBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(vela_server::services::provider_runtime::RuntimePlan {
            resource_key: Some(vela_server::services::provider_runtime::ResourceKey(
                [1; 32],
            )),
            ..vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            )
        })
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(Resource))
    }
}

pub struct InvalidMetadataResource {
    pub panic: bool,
}
impl RuntimeResource for InvalidMetadataResource {
    fn resource_key(&self) -> Option<vela_server::services::provider_runtime::ResourceKey> {
        assert!(!self.panic, "fixture metadata callback panic");
        Some(vela_server::services::provider_runtime::ResourceKey(
            [2; 32],
        ))
    }
    fn unload(&self) -> bool {
        true
    }
}

pub struct InvalidMetadataBuilder {
    pub panic: bool,
}
impl RuntimeMaterializer for InvalidMetadataBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(vela_server::services::provider_runtime::RuntimePlan {
            resource_key: Some(vela_server::services::provider_runtime::ResourceKey(
                [1; 32],
            )),
            ..vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            )
        })
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok(Arc::new(InvalidMetadataResource { panic: self.panic }))
    }
}

pub struct GatedBuilder {
    pub entered: tokio::sync::mpsc::UnboundedSender<()>,
    pub release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}
impl RuntimeMaterializer for GatedBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        Ok(Arc::new(Resource))
    }
}

pub fn gated_manager(
    entered: tokio::sync::mpsc::UnboundedSender<()>,
    release: std::sync::mpsc::Receiver<()>,
    pilot: PilotAdmission,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::with_estimate_store(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 0,
            max_waiters: 8,
            max_resident_bytes: Some(40),
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 1000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 1000,
        },
        Arc::new(GatedBuilder {
            entered,
            release: std::sync::Mutex::new(release),
        }),
        AdmissionGate::open(),
        Arc::new(vela_server::services::provider::runtime::FixedMemoryProbe::large()),
        Arc::new(vela_server::services::provider_runtime::MemoryEstimateStore::default()),
        pilot,
    )
    .unwrap()
}

pub fn pilot_manager(count: Arc<AtomicUsize>) -> (Arc<ProviderRuntimeManager>, PilotAdmission) {
    let pilot = PilotAdmission::new(true);
    (manager_with_pilot(count, pilot.clone()), pilot)
}

/// A resource whose native work has not finished yet: `unload` would fail until `ready` is set.
pub struct GatedUnloadResource {
    pub ready: Arc<std::sync::atomic::AtomicBool>,
    pub unloads: Arc<AtomicUsize>,
}
impl RuntimeResource for GatedUnloadResource {
    fn unload_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    fn unload(&self) -> bool {
        self.unloads.fetch_add(1, Ordering::SeqCst);
        self.ready.load(Ordering::Acquire)
    }
}

pub struct GatedUnloadBuilder(pub Arc<GatedUnloadResource>);
impl RuntimeMaterializer for GatedUnloadBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok(self.0.clone())
    }
}
