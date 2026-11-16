use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::{AssetAcquirer, AssetError, MODELS_ROOT, ModelPreparation, prepare_models_in};

static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "provider-model-preparation-{}-{}",
            std::process::id(),
            NEXT_TEMP_DIR.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct FixtureAcquirer {
    calls: AtomicUsize,
    fail: bool,
}

impl FixtureAcquirer {
    fn successful() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            fail: false,
        }
    }

    fn failing() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            fail: true,
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl AssetAcquirer for FixtureAcquirer {
    fn acquire(&self, _: &str, destination: &Path) -> Result<(), AssetError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        if self.fail {
            fs::write(destination, b"partial model bytes").unwrap();
            return Err(AssetError::Download("fixture failure".into()));
        }
        fs::write(destination, b"model bytes").unwrap();
        Ok(())
    }
}

#[test]
fn remote_and_unknown_adapters_do_not_acquire_assets() {
    let acquirer = FixtureAcquirer::successful();
    let root = TempDir::new();

    assert!(matches!(
        prepare_models_in(&acquirer, root.path(), "openai").unwrap(),
        ModelPreparation::NotRequired
    ));
    assert!(matches!(
        prepare_models_in(&acquirer, root.path(), "missing-adapter").unwrap(),
        ModelPreparation::NotRequired
    ));
    assert_eq!(acquirer.calls(), 0);
}

#[test]
fn local_adapter_prepares_assets_once_into_its_declared_directory() {
    let acquirer = FixtureAcquirer::successful();
    let root = TempDir::new();

    let prepared = prepare_models_in(&acquirer, root.path(), "gipformer_sherpa_offline").unwrap();
    assert!(matches!(prepared, ModelPreparation::Ready { .. }));

    let model_dir = root.path().join("ASR/gipformer");
    for asset in crate::providers::asr::gipformer::assets::CORE_ASSETS {
        assert!(model_dir.join(asset.path).is_file());
    }

    assert!(matches!(
        prepare_models_in(&acquirer, root.path(), "gipformer_sherpa_offline").unwrap(),
        ModelPreparation::Ready { .. }
    ));
    assert_eq!(acquirer.calls(), 4);
}

#[test]
fn failed_preparation_keeps_adapter_and_original_error_and_cleans_partial_file() {
    let acquirer = FixtureAcquirer::failing();
    let root = TempDir::new();

    let error = prepare_models_in(&acquirer, root.path(), "gipformer_sherpa_offline").unwrap_err();

    assert_eq!(error.adapter, "gipformer_sherpa_offline");
    assert!(
        matches!(error.source, AssetError::Download(ref reason) if reason == "fixture failure")
    );
    assert!(
        !root
            .path()
            .join("ASR/gipformer/encoder.int8.onnx.part")
            .exists()
    );
}

#[test]
fn preparation_finds_builtin_speaker_through_local_registration_fallback() {
    let acquirer = FixtureAcquirer::successful();
    let root = TempDir::new();

    let prepared = prepare_models_in(&acquirer, root.path(), "campplus_sherpa").unwrap();

    assert!(matches!(prepared, ModelPreparation::Ready { .. }));
    assert!(
        root.path()
            .join("Speaker/campplus-198893102/campplus.onnx")
            .is_file()
    );
    assert_eq!(acquirer.calls(), 1);
}

#[test]
fn every_local_registration_uses_the_same_directory_as_its_model_paths() {
    let root = Path::new(MODELS_ROOT);
    let registry = crate::providers::compiled_provider_adapter_registry();

    for descriptor in registry.list(None) {
        if let Some(local) = registry.local(descriptor.adapter) {
            assert_eq!(
                root.join(local.assets.directory()),
                model_dir_for(descriptor.adapter),
                "{}",
                descriptor.adapter,
            );
        }
    }

    assert_eq!(
        root.join(crate::providers::speaker::assets::DIRECTORY),
        crate::providers::speaker::assets::model_dir()
    );
}

fn model_dir_for(adapter: &str) -> std::path::PathBuf {
    match adapter {
        "gipformer_sherpa_offline" => crate::providers::asr::gipformer::assets::model_dir(),
        "sensevoice_sherpa_offline" => crate::providers::asr::sensevoice::assets::model_dir(),
        "zipformer_sherpa" => crate::providers::asr::zipformer::assets::model_dir(),
        "silero_onnx" => crate::providers::vad::silero::assets::model_dir(),
        "kokoro_vi_onnx" => crate::providers::tts::kokoro_vi::assets::model_dir(),
        "kokoro_vi_lite_onnx" => crate::providers::tts::kokoro_vi_lite::assets::model_dir(),
        "vieneu" => crate::providers::tts::vieneu::assets::model_dir(),
        "vifasttts_onnx" => crate::providers::tts::vifasttts::assets::model_dir(),
        "zerotts_onnx" => crate::providers::tts::zerotts::assets::model_dir(),
        other => panic!("unhandled local registration: {other}"),
    }
}
