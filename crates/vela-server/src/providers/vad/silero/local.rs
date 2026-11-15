use crate::{
    config::SileroOnnxConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "silero_onnx";
pub(super) const MODEL_ID: &str = "silero_vad_v5";
pub(super) const DEFAULT_THREADS: i32 = 1;

struct SileroOnnxPlanner;
static PLANNER: SileroOnnxPlanner = SileroOnnxPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

impl LocalRuntimeAdapter for SileroOnnxPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: SileroOnnxConfig = serde_json::from_value(effective_config).map_err(|_| {
            ProviderLoadError::Configuration("invalid Silero local runtime config".into())
        })?;
        // Thresholds and capture timing are logical LoadedVad state, not ONNX-session state.
        Ok(LocalRuntimePlan::onnx(
            ADAPTER_ID,
            config.model,
            serde_json::json!({}),
        ))
    }
}
