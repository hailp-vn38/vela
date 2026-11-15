//! Shared helpers used by adapter owned provider factories.

use crate::{
    config::RuntimeConfig,
    providers::{AssetError, ProviderLoadError},
};

/// Local execution width is deployment owned and bounded. Values outside that range are refused.
pub(crate) fn validate_threads(
    adapter: &str,
    runtime: &RuntimeConfig,
) -> Result<(), ProviderLoadError> {
    if (1..=128).contains(&runtime.onnx.threads_for(adapter)) {
        Ok(())
    } else {
        Err(ProviderLoadError::Configuration(
            "local provider requires server threads in 1..=128".into(),
        ))
    }
}

/// sherpa-onnx takes model files as strings.
pub(crate) fn path(path: &std::path::Path) -> String {
    path.display().to_string()
}

/// A resolved asset set is a precondition of building.
pub(crate) fn resolve<T>(assets: Result<T, AssetError>) -> Result<T, ProviderLoadError> {
    assets.map_err(ProviderLoadError::from)
}

/// Logical requirements come from the compiled adapter contract, never DB internal fields.
pub fn local_model_identity(adapter: &str) -> Option<&'static str> {
    super::registry::compiled_provider_adapter_registry()
        .local(adapter)
        .map(|local| local.model_identity)
        .or_else(|| super::speaker::local::registration(adapter).map(|local| local.model_identity))
}

/// Internal effective configuration is distinct from canonical Admin desired configuration.
pub(crate) fn effective_local_config(
    adapter: &str,
    mut value: serde_json::Value,
    runtime: &RuntimeConfig,
) -> Result<serde_json::Value, ProviderLoadError> {
    let object = value.as_object_mut().ok_or_else(|| {
        ProviderLoadError::Configuration("provider config must be an object".into())
    })?;
    let registration = super::registry::compiled_provider_adapter_registry().registration(adapter);
    if let Some(local) = registration.and_then(|item| item.local.as_ref()) {
        if !local.preserve_model_selection || !object.contains_key("model") {
            object.insert("model".into(), local.model_identity.into());
        }
        object.insert(
            "num_threads".into(),
            runtime.onnx.threads_for(adapter).into(),
        );
    }
    if let Some(apply_deployment_config) = registration.and_then(|item| item.deployment_config) {
        apply_deployment_config(object, runtime);
    }
    Ok(value)
}

#[cfg(test)]
mod tests;
