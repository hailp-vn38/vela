//! Provider-registry-backed secret lookups. Redacted secret types live in the `secrets` crate.
pub use ::secrets::secrets::*;

/// Whether a provider adapter accepts a persisted or environment-backed credential.
pub fn adapter_supports_credential(adapter: &str) -> bool {
    crate::providers::compiled_provider_adapter_registry()
        .registration(adapter)
        .is_some_and(|registration| registration.supports_credential)
}

/// Fallback environment credential for remote provider adapters.
pub fn provider_secret_env(key: &str, adapter: &str) -> Option<String> {
    if !adapter_supports_credential(adapter) {
        return None;
    }
    Some(format!("VOICE_PROVIDER_{}_API_KEY", env_key(key)?))
}

#[cfg(test)]
mod deployment_name_tests {
    use super::*;

    #[test]
    fn provider_credentials_are_derived_only_for_remote_adapters() {
        assert_eq!(
            provider_secret_env("llm_abc123", "openai").as_deref(),
            Some("VOICE_PROVIDER_LLM_ABC123_API_KEY")
        );
        assert_eq!(
            provider_secret_env("tts_v1", "chillaudio_ws").as_deref(),
            Some("VOICE_PROVIDER_TTS_V1_API_KEY")
        );
        assert!(provider_secret_env("vad_local", "silero_onnx").is_none());
        assert!(provider_secret_env("INVALID-NAME", "openai").is_none());
    }
}
