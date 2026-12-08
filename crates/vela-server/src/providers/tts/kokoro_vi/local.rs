use crate::{
    config::KokoroViOnnxConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "kokoro_vi_onnx";
pub(super) const MODEL_ID: &str = "kokoro_vi_contextbox";
pub(super) const DEFAULT_THREADS: i32 = 2;

struct KokoroViOnnxPlanner;
static PLANNER: KokoroViOnnxPlanner = KokoroViOnnxPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

impl LocalRuntimeAdapter for KokoroViOnnxPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let mut config: KokoroViOnnxConfig =
            serde_json::from_value(effective_config).map_err(|_| {
                ProviderLoadError::Configuration("invalid Kokoro local runtime config".into())
            })?;
        if !config.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid Kokoro local runtime config".into(),
            ));
        }
        // Voicepack/speed remain physical until Kokoro gains a request-level voice selection.
        config.preload = false;
        let model = config.model.clone();
        let spec = serde_json::to_value(config)
            .map_err(|_| ProviderLoadError::Configuration("invalid Kokoro physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, model, spec))
    }
}
