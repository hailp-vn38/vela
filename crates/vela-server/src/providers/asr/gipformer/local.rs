use crate::{
    config::GipformerSherpaOfflineConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "gipformer_sherpa_offline";
pub(super) const MODEL_ID: &str = "gipformer15_vi_int8";
pub(super) const DEFAULT_THREADS: i32 = 4;

struct GipformerSherpaOfflinePlanner;
static PLANNER: GipformerSherpaOfflinePlanner = GipformerSherpaOfflinePlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

#[derive(serde::Serialize)]
struct PhysicalSpec {
    decoding_method: crate::config::TransducerDecodingMethod,
    max_active_paths: i32,
}

impl LocalRuntimeAdapter for GipformerSherpaOfflinePlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: GipformerSherpaOfflineConfig = serde_json::from_value(effective_config)
            .map_err(|_| {
                ProviderLoadError::Configuration("invalid Gipformer local runtime config".into())
            })?;
        if config.language != "vi-VN" || !(1..=10_000).contains(&config.max_active_paths) {
            return Err(ProviderLoadError::Configuration(
                "invalid Gipformer local runtime config".into(),
            ));
        }
        let spec = serde_json::to_value(PhysicalSpec {
            decoding_method: config.decoding_method,
            max_active_paths: config.max_active_paths,
        })
        .map_err(|_| ProviderLoadError::Configuration("invalid Gipformer physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, config.model, spec))
    }
}
