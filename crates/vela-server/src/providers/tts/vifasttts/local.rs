use crate::{
    config::VifastttsOnnxConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "vifasttts_onnx";
pub(super) const MODEL_ID: &str = "vifasttts_ngochuyen_small";
pub(super) const DEFAULT_THREADS: i32 = 2;

struct VifastttsOnnxPlanner;
static PLANNER: VifastttsOnnxPlanner = VifastttsOnnxPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

impl LocalRuntimeAdapter for VifastttsOnnxPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let mut config: VifastttsOnnxConfig =
            serde_json::from_value(effective_config).map_err(|_| {
                ProviderLoadError::Configuration("invalid ViFastTts local runtime config".into())
            })?;
        if !config.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid ViFastTts local runtime config".into(),
            ));
        }
        config.preload = false;
        let model = config.model.clone();
        let spec = serde_json::to_value(config).map_err(|_| {
            ProviderLoadError::Configuration("invalid ViFastTts physical spec".into())
        })?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, model, spec))
    }
}
