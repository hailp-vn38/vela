use crate::providers::{
    capabilities::{CapabilityDiscoveryMode, DiscoverySource, ProviderCapabilities},
    descriptor::{ProviderConfigSchema, ProviderDescriptor, ProviderType},
    registry::ProviderAdapterRegistration,
    tts::{TtsAdapterRules, TtsSelection},
};
use crate::{
    audio::PcmF32Mono,
    providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "qualification_tts",
    provider_type: ProviderType::Tts,
    display_name: "Qualification TTS",
    description: "Deterministic TTS for Mandatory Qualification.",
    config_schema: ProviderConfigSchema { fields: &[] },
    capabilities: ProviderCapabilities {
        models: None,
        voices: None,
        languages: None,
        streaming: Some(true),
        offline: Some(true),
        tool_calling: None,
        vision: None,
        input_sample_rates: None,
        channels: None,
        provider_output_sample_rates: Some(&[24_000]),
        voice_delivery_sample_rates: Some(&[24_000]),
    },
    discovery: CapabilityDiscoveryMode {
        models: DiscoverySource::Unsupported,
        voices: DiscoverySource::Unsupported,
        languages: DiscoverySource::Unsupported,
    },
};
struct TtsRules;
static TTS_RULES: TtsRules = TtsRules;

impl TtsAdapterRules for TtsRules {
    fn binding(&self, _config_json: &str) -> Option<TtsSelection> {
        Some(TtsSelection::Default)
    }

    fn voice_catalog(
        &self,
        model_or_voice_spec: Option<&str>,
        runtime_default_voice: Option<&str>,
    ) -> crate::providers::tts::voice_catalog::VoiceCatalog {
        super::voice_catalog::fallback_voice_catalog(model_or_voice_spec, runtime_default_voice)
    }

    fn match_voice(
        &self,
        _model_or_voice_spec: Option<&str>,
        _runtime_default_voice: Option<&str>,
        candidate: &str,
    ) -> Option<(String, crate::providers::tts::voice_catalog::VoiceGender)> {
        super::voice_catalog::fallback_match_voice(candidate)
    }
}

pub static REGISTRATION: ProviderAdapterRegistration = ProviderAdapterRegistration::remote(
    &DESCRIPTOR,
    None,
    crate::providers::registry::AdapterFactory::Tts(&FACTORY),
)
.with_config_validator(validate_config)
.with_tts(&TTS_RULES);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredQualificationTtsConfig {}

fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredQualificationTtsConfig, _>(value, |_| {
        true
    })
}
pub struct QualificationTts;
impl TtsProvider for QualificationTts {
    fn adapter(&self) -> &'static str {
        "qualification_tts"
    }
    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(QualificationWorker))
    }
}

struct QualificationWorker;
impl TtsWorker for QualificationWorker {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        on_pcm(PcmF32Mono::new(vec![0.0; 240], 24_000))
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{ProviderLoadError, factory::TtsFactory},
};

#[cfg(feature = "qualification-providers")]
struct QualificationTtsFactory;

impl TtsFactory for QualificationTtsFactory {
    fn adapter(&self) -> &'static str {
        "qualification_tts"
    }
    fn model_identity<'a>(
        &self,
        _: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        Ok(None)
    }
    fn build(
        &self,
        config: &TtsInstanceConfig,
        _: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::QualificationTts(_) => Ok(Arc::new(
                crate::providers::tts::qualification_tts::QualificationTts,
            )),
            _ => Err(ProviderLoadError::Configuration(
                "qualification TTS received another config".into(),
            )),
        }
    }
}

#[cfg(feature = "qualification-providers")]
static FACTORY: QualificationTtsFactory = QualificationTtsFactory;
