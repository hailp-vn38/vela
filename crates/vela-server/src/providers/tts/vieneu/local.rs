use crate::{
    config::VieneuNativeConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "vieneu";
pub(super) const MODEL_ID: &str = super::config::MODEL_ID;
pub(super) const DEFAULT_THREADS: i32 = 2;

struct VieneuNativePlanner;
static PLANNER: VieneuNativePlanner = VieneuNativePlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

#[derive(serde::Serialize)]
struct PhysicalSpec<'a> {
    model: &'a str,
}

impl LocalRuntimeAdapter for VieneuNativePlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: VieneuNativeConfig = serde_json::from_value(effective_config)
            .map_err(|_| ProviderLoadError::Configuration("invalid native VieNeu config".into()))?;
        if !config.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid native VieNeu selection".into(),
            ));
        }
        // Voices within one model share a pool; distinct models need distinct physical resources.
        let spec = serde_json::to_value(PhysicalSpec {
            model: &config.model,
        })
        .map_err(|_| ProviderLoadError::Configuration("invalid native VieNeu spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, config.model, spec))
    }
}
