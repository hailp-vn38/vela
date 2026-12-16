use crate::{
    config::BambuOnnxConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "bambu_onnx";
pub(super) const MODEL_ID: &str = "bambu_breeze_v1";
/// The model card measured 4 threads as the fastest on CPU; 8 was slower.
pub(super) const DEFAULT_THREADS: i32 = 4;

struct BambuOnnxPlanner;
static PLANNER: BambuOnnxPlanner = BambuOnnxPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

impl LocalRuntimeAdapter for BambuOnnxPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let mut config: BambuOnnxConfig =
            serde_json::from_value(effective_config).map_err(|_| {
                ProviderLoadError::Configuration("invalid Bambu local runtime config".into())
            })?;
        if !config.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid Bambu local runtime config".into(),
            ));
        }
        config.preload = false;
        let model = config.model.clone();
        let spec = serde_json::to_value(config)
            .map_err(|_| ProviderLoadError::Configuration("invalid Bambu physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, model, spec))
    }
}
