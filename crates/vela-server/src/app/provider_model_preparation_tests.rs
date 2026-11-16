use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::BootstrapError;

use crate::{
    config::AppConfig,
    providers::{
        assets::{AssetAcquirer, AssetError, prepare_models_in},
        test_support::TempDir,
    },
};

struct FailingAcquirer(AtomicUsize);

impl AssetAcquirer for FailingAcquirer {
    fn acquire(&self, _: &str, _: &Path) -> Result<(), AssetError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(AssetError::Download("offline fixture".into()))
    }
}

#[test]
fn boot_model_preparation_error_keeps_adapter_and_original_reason() {
    let config: AppConfig = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"

[provider_defaults]
vad = "vad"
asr = "asr"
llm = "llm"
tts = "tts"

[providers.vad.instances.vad]
adapter = "silero_onnx"
"#,
    )
    .unwrap();
    let root = TempDir::new();
    let acquirer = FailingAcquirer(AtomicUsize::new(0));

    let error = super::ensure_declared_assets_with(&config, |adapter| {
        prepare_models_in(&acquirer, root.path(), adapter)
    })
    .map_err(BootstrapError::from)
    .unwrap_err();

    assert!(matches!(
        &error,
        BootstrapError::ProviderModels(preparation)
            if preparation.adapter == "silero_onnx"
                && matches!(&preparation.source, AssetError::Download(reason) if reason == "offline fixture")
    ));
    assert_eq!(acquirer.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        error.to_string(),
        "provider_models_startup_failed: provider silero_onnx model preparation failed: provider asset download failed: offline fixture"
    );
}
