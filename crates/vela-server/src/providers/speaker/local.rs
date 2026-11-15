use crate::{
    providers::{LocalRuntimeAdapter, ProviderLoadError},
    services::provider_runtime::LocalRuntimePlan,
};

pub(in crate::providers) const ADAPTER_ID: &str = "campplus_sherpa";
pub(in crate::providers) const MODEL_ID: &str = "campplus_zh_en_advanced";
pub(in crate::providers) const DEFAULT_THREADS: i32 = 1;

struct CampPlusPlanner;
static PLANNER: CampPlusPlanner = CampPlusPlanner;
pub(in crate::providers) static LOCAL_RUNTIME: &dyn LocalRuntimeAdapter = &PLANNER;
pub(in crate::providers) static LOCAL_REGISTRATION:
    crate::providers::registry::LocalAdapterRegistration =
    crate::providers::registry::LocalAdapterRegistration::new(
        &super::assets::ASSETS,
        LOCAL_RUNTIME,
        MODEL_ID,
        DEFAULT_THREADS,
    );

pub(in crate::providers) fn registration(
    adapter: &str,
) -> Option<&'static crate::providers::registry::LocalAdapterRegistration> {
    (adapter == ADAPTER_ID).then_some(&LOCAL_REGISTRATION)
}

impl LocalRuntimeAdapter for CampPlusPlanner {
    fn adapter_id(&self) -> &'static str {
        ADAPTER_ID
    }

    fn physical_plan(
        &self,
        config: serde_json::Value,
    ) -> Result<LocalRuntimePlan, ProviderLoadError> {
        if !config.is_object() {
            return Err(ProviderLoadError::Configuration(
                "invalid speaker config".into(),
            ));
        }
        Ok(LocalRuntimePlan::onnx_with_replicas(
            ADAPTER_ID,
            MODEL_ID,
            serde_json::json!({"preprocessing":"pcm16-mono16k-v1"}),
            1,
        ))
    }
}
