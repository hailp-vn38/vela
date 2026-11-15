use super::TtsSelection;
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
}
