use serde_json::Value;

use crate::{
    config::CampPlusConfig,
    providers::provider_config::{ProviderConfigError, canonical},
};

pub(crate) fn validate_config(adapter: &str, value: &Value) -> Result<String, ProviderConfigError> {
    match adapter {
        "campplus_sherpa" => canonical::<CampPlusConfig, _>(value, CampPlusConfig::valid),
        #[cfg(feature = "qualification-providers")]
        "qualification_speaker" => canonical::<CampPlusConfig, _>(value, CampPlusConfig::valid),
        _ => Err(ProviderConfigError::Invalid),
    }
}
