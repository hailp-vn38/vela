use super::TtsSelection;
use super::voice_catalog::{VoiceCatalog, VoiceGender};
use serde_json::Value;

/// Selection and runtime metadata owned by one compiled TTS adapter.
pub trait TtsAdapterRules: Sync {
    /// Resolve the selection pinned to a logical provider view.
    fn binding(&self, config_json: &str) -> Option<TtsSelection>;

    /// Config-dependent capabilities, when the adapter exposes them.
    fn runtime_capabilities(&self, _config_json: &str) -> Option<Value> {
        None
    }

    /// Language inferred from a voice when a diagnostic request omits it.
    fn diagnostic_language(&self, _voice: &str) -> Option<&'static str> {
        None
    }

    /// Whether diagnostics validate the logical runtime's effective selection instead of the raw
    /// request. Most adapters validate exactly what the caller supplied.
    fn validates_effective_selection(&self) -> bool {
        false
    }

    /// Voice catalog for one adapter model and its optional deployment default.
    fn voice_catalog(
        &self,
        model_or_voice_spec: Option<&str>,
        runtime_default_voice: Option<&str>,
    ) -> VoiceCatalog;

    /// Matches a candidate against this adapter's canonical voice IDs.
    fn match_voice(
        &self,
        model_or_voice_spec: Option<&str>,
        runtime_default_voice: Option<&str>,
        candidate: &str,
    ) -> Option<(String, VoiceGender)>;

    /// Infers a gender from an adapter voice belonging to another model family.
    fn family_gender(&self, _candidate: &str) -> Option<VoiceGender> {
        None
    }
}
