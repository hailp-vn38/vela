use crate::{
    config::SenseVoiceSherpaOfflineConfig,
    providers::{LocalRuntimeAdapter, ProviderLoadError, asr::sensevoice::config},
    services::provider_runtime::LocalRuntimePlan,
};

pub(super) const ADAPTER_ID: &str = "sensevoice_sherpa_offline";
pub(super) const MODEL_ID: &str = "sensevoice_small_int8";
pub(super) const DEFAULT_THREADS: i32 = 4;

struct SenseVoiceSherpaOfflinePlanner;
static PLANNER: SenseVoiceSherpaOfflinePlanner = SenseVoiceSherpaOfflinePlanner;
pub(super) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;

#[derive(serde::Serialize)]
struct PhysicalSpec {
    language: String,
    use_itn: bool,
}

impl LocalRuntimeAdapter for SenseVoiceSherpaOfflinePlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        effective_config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        let config: SenseVoiceSherpaOfflineConfig = serde_json::from_value(effective_config)
            .map_err(|_| {
                ProviderLoadError::Configuration("invalid SenseVoice local runtime config".into())
            })?;
        if !config::valid_language(&config.language) || config.num_threads <= 0 {
            return Err(ProviderLoadError::Configuration(
                "invalid SenseVoice local runtime config".into(),
            ));
        }
        // sherpa-onnx bakes language and ITN into OfflineRecognizer, so both affect native state.
        let spec = serde_json::to_value(PhysicalSpec {
            language: config.language,
            use_itn: config.use_itn,
        })
        .map_err(|_| ProviderLoadError::Configuration("invalid SenseVoice physical spec".into()))?;
        Ok(LocalRuntimePlan::onnx(ADAPTER_ID, config.model, spec))
    }
}
