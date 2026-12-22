//! The TTS providers `/v1` exposes: every enabled one as `tts/<provider key>`, and the server
//! default also as `tts`.

use crate::{
    database::DesiredProvider,
    providers::provider_config,
    services::inference_api::{InferenceApi, InferenceError},
};

const PREFIX: &str = "tts/";
/// Names of the server default TTS provider. `tts-1` is what OpenAI clients send by default.
const DEFAULT_NAMES: [&str; 2] = ["tts", "tts-1"];

#[derive(Clone, Debug)]
pub struct SpeechModel {
    /// `tts/<provider key>`.
    pub model_id: String,
    /// Whether this is the server default, which also answers to `tts`.
    pub is_default: bool,
    pub provider: DesiredProvider,
}

impl InferenceApi {
    pub async fn speech_models(&self) -> Result<Vec<SpeechModel>, InferenceError> {
        let database = self.database.as_ref().ok_or(InferenceError::Internal)?;
        let default = database
            .server_provider_defaults()
            .await
            .map_err(|_| InferenceError::Internal)?
            .into_iter()
            .find_map(|(kind, key)| (kind == "tts").then_some(key));
        let providers = database
            .enabled_provider_rows()
            .await
            .map_err(|_| InferenceError::Internal)?;
        Ok(providers
            .into_iter()
            .filter(|provider| provider.kind == "tts")
            .filter_map(|mut provider| {
                // The same normalized config Voice loads, so both share one runtime.
                provider.config_json =
                    provider_config::validate_raw(&provider.adapter, &provider.config_json).ok()?;
                Some(SpeechModel {
                    model_id: format!("{PREFIX}{}", provider.key),
                    is_default: default.as_deref() == Some(provider.key.as_str()),
                    provider,
                })
            })
            .collect())
    }

    /// Resolves `tts/<provider key>`, or a name of the server default.
    pub async fn resolve_speech_model(
        &self,
        requested: &str,
    ) -> Result<SpeechModel, InferenceError> {
        let by_default = DEFAULT_NAMES.contains(&requested);
        if !by_default && !requested.starts_with(PREFIX) {
            return Err(InferenceError::ModelNotFound);
        }
        self.speech_models()
            .await?
            .into_iter()
            .find(|model| {
                if by_default {
                    model.is_default
                } else {
                    model.model_id == requested
                }
            })
            .ok_or(InferenceError::ModelNotFound)
    }
}
