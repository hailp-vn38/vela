use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::{
    AssetAcquirer, AssetError, MODELS_ROOT, ModelPreparation, ProviderAssetManager,
    prepare_models_in,
};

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
    let expected_paths: [(&dyn ProviderAssetManager, fn() -> std::path::PathBuf); 9] = [
        (
            crate::providers::asr::gipformer::assets::ASSETS,
            crate::providers::asr::gipformer::assets::model_dir,
        ),
        (
            crate::providers::asr::sensevoice::assets::ASSETS,
            crate::providers::asr::sensevoice::assets::model_dir,
        ),
        (
            crate::providers::asr::zipformer::assets::ASSETS,
            crate::providers::asr::zipformer::assets::model_dir,
        ),
        (
            crate::providers::vad::silero::assets::ASSETS,
            crate::providers::vad::silero::assets::model_dir,
        ),
        (
            crate::providers::tts::kokoro_vi::assets::ASSETS,
            crate::providers::tts::kokoro_vi::assets::model_dir,
        ),
        (
            crate::providers::tts::kokoro_vi_lite::assets::ASSETS,
            crate::providers::tts::kokoro_vi_lite::assets::model_dir,
        ),
        (
            crate::providers::tts::vieneu::assets::ASSETS,
            crate::providers::tts::vieneu::assets::model_dir,
        ),
        (
            crate::providers::tts::vifasttts::assets::ASSETS,
            crate::providers::tts::vifasttts::assets::model_dir,
        ),
        (
            crate::providers::tts::zerotts::assets::ASSETS,
            crate::providers::tts::zerotts::assets::model_dir,
        ),
    ];
    let mut checked = vec![false; expected_paths.len()];

    for descriptor in registry.list(None) {
        if let Some(local) = registry.local(descriptor.adapter) {
            let (index, (_, model_dir)) = expected_paths
                .iter()
                .enumerate()
                .find(|(_, (assets, _))| std::ptr::eq(*assets, local.assets))
                .unwrap_or_else(|| panic!("unhandled local asset manager: {}", descriptor.adapter));
            assert_eq!(
                root.join(local.assets.directory()),
                model_dir(),
                "{}",
                descriptor.adapter,
            );
            checked[index] = true;
        }
    }

    assert!(checked.into_iter().all(|was_checked| was_checked));

    let speaker = crate::providers::local_runtime::local_registration(
        crate::providers::speaker::local::ADAPTER_ID,
    )
    .expect("Speaker must be available through the local registration fallback");
    assert_eq!(
        root.join(speaker.assets.directory()),
        crate::providers::speaker::assets::model_dir()
    );
}
