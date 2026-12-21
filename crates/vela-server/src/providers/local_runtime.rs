//! Adapter-owned planning for shareable local native resources.

use crate::{
    providers::{
        ProviderLoadError, assets::ProviderAssetManager,
        registry::compiled_provider_adapter_registry,
    },
    services::provider_runtime::LocalRuntimePlan,
};

/// Plans only native state. Provider factories retain construction responsibility.
pub trait LocalRuntimeAdapter: Send + Sync {
    fn adapter_id(&self) -> &'static str;
    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError>;
}

pub(super) fn local_registration(
    adapter: &str,
) -> Option<&'static crate::providers::registry::LocalAdapterRegistration> {
    compiled_provider_adapter_registry()
        .local(adapter)
        .or_else(|| super::speaker::local::registration(adapter))
}

pub(crate) fn local_runtime_adapter(adapter: &str) -> Option<&'static dyn LocalRuntimeAdapter> {
    local_registration(adapter).map(|local| local.planner)
}

/// Every adapter that loads model files from this host, with the descriptor that names it.
pub(crate) fn local_model_packages() -> Vec<(
    &'static crate::providers::ProviderDescriptor,
    &'static dyn ProviderAssetManager,
)> {
    let registry = compiled_provider_adapter_registry();
    let mut packages: Vec<_> = registry
        .local_adapters()
        .filter_map(|(adapter, local)| {
            registry
                .get(adapter)
                .map(|descriptor| (descriptor, local.assets))
        })
        .collect();
    packages.push((
        &super::speaker::descriptor::DESCRIPTOR,
        super::speaker::local::LOCAL_REGISTRATION.assets,
    ));
    packages
}

pub(crate) fn local_asset_manager(adapter: &str) -> Option<&'static dyn ProviderAssetManager> {
    local_registration(adapter).map(|local| local.assets)
}

pub(crate) fn local_default_peak_bytes_per_replica(adapter: &str) -> Option<u64> {
    local_registration(adapter).map(|local| local.default_peak_bytes_per_replica)
}

pub(crate) fn local_default_threads(adapter: &str) -> Option<i32> {
    local_registration(adapter).map(|local| local.default_threads)
}

/// Whether `adapter` runs its sessions on the process ONNX Runtime environment.
pub(crate) fn local_uses_onnx_runtime(adapter: &str) -> bool {
    local_registration(adapter).is_some_and(|local| local.onnx_runtime_sessions)
}

pub(crate) fn local_default_thread_map() -> std::collections::BTreeMap<String, i32> {
    let registry = compiled_provider_adapter_registry();
    let mut threads = registry
        .list(None)
        .filter_map(|descriptor| {
            registry
                .local(descriptor.adapter)
                .map(|local| (descriptor.adapter.to_owned(), local.default_threads))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    threads.insert(
        super::speaker::local::ADAPTER_ID.into(),
        super::speaker::local::LOCAL_REGISTRATION.default_threads,
    );
    threads
}

/// Resident native width that one configured instance of `adapter` owns. `instance_config` is the
/// adapter's own configuration object; deployment-owned model and thread settings are applied
/// before planning. Returns `None` for remote adapters and plans whose topology follows generic
/// worker capacity.
pub fn configured_physical_replicas(
    adapter: &str,
    instance_config: serde_json::Value,
    runtime: &crate::config::RuntimeConfig,
) -> Option<usize> {
    let effective = crate::providers::factory_support::effective_local_config(
        adapter,
        instance_config,
        runtime,
    )
    .ok()?;
    let planner = local_runtime_adapter(adapter)?;
    let plan = planner.physical_plan(effective).ok()?;
    match plan.physical_capacity() {
        crate::services::provider_runtime::PhysicalCapacity::FollowsLogicalCapacity => None,
        crate::services::provider_runtime::PhysicalCapacity::Replicas(replicas) => Some(replicas),
    }
}
