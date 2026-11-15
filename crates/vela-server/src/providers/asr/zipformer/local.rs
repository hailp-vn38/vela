use crate::{
    config::ZipformerSherpaConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "zipformer_sherpa";
pub(super) const MODEL_ID: &str = "zipformer_vi_streaming";
pub(super) const DEFAULT_THREADS: i32 = 2;

struct ZipformerSherpaPlanner;
static PLANNER: ZipformerSherpaPlanner = ZipformerSherpaPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

#[derive(serde::Serialize)]
struct PhysicalSpec {
    decoding_method: crate::config::TransducerDecodingMethod,
}

impl LocalRuntimeAdapter for ZipformerSherpaPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: ZipformerSherpaConfig =
            serde_json::from_value(effective_config).map_err(|_| {
                ProviderLoadError::Configuration("invalid Zipformer local runtime config".into())
            })?;
        let spec = serde_json::to_value(PhysicalSpec {
            decoding_method: config.decoding_method,
        })
        .map_err(|_| ProviderLoadError::Configuration("invalid Zipformer physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, config.model, spec))
    }
}
