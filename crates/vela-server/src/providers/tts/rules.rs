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
}
