use crate::{
    config::ZeroTtsOnnxConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError, tts::zerotts::descriptor},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "zerotts_onnx";
pub(super) const MODEL_ID: &str = "zerotts_default";
pub(super) const DEFAULT_THREADS: i32 = 2;

struct ZeroTtsOnnxPlanner;
static PLANNER: ZeroTtsOnnxPlanner = ZeroTtsOnnxPlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

#[derive(serde::Serialize)]
struct PhysicalSpec {
    delivery_mode: crate::config::ZeroTtsDeliveryMode,
}

impl LocalRuntimeAdapter for ZeroTtsOnnxPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: ZeroTtsOnnxConfig = serde_json::from_value(effective_config).map_err(|_| {
            ProviderLoadError::Configuration("invalid ZeroTTS local runtime config".into())
        })?;
        let supported = descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == config.voice));
        if !supported || config.language != "vi-VN" || config.num_threads <= 0 {
            return Err(ProviderLoadError::Configuration(
                "invalid ZeroTTS local runtime config".into(),
            ));
        }
        // Voice/language select an embedding from the shared registry, not resident ONNX state.
        let spec = serde_json::to_value(PhysicalSpec {
            delivery_mode: config.delivery_mode,
        })
        .map_err(|_| ProviderLoadError::Configuration("invalid ZeroTTS physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, config.model, spec))
    }
}
