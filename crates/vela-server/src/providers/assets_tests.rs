use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::{AssetAcquirer, AssetError, MODELS_ROOT, ModelPreparation, prepare_models_in};
use crate::providers::test_support::TempDir;

type ModelDirFn = fn() -> std::path::PathBuf;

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

    let first_run_calls = acquirer.calls();
    assert_eq!(
        first_run_calls,
        crate::providers::asr::gipformer::assets::CORE_ASSETS.len()
    );

    assert!(matches!(
        prepare_models_in(&acquirer, root.path(), "gipformer_sherpa_offline").unwrap(),
        ModelPreparation::Ready { .. }
    ));
    assert_eq!(
        acquirer.calls(),
        first_run_calls,
        "second run must not acquire"
    );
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
    let model_dir = root.path().join("ASR/gipformer");
    let first_asset = crate::providers::asr::gipformer::assets::CORE_ASSETS[0].path;
    assert!(!model_dir.join(format!("{first_asset}.part")).exists());
    assert!(!model_dir.join(first_asset).exists());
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
    let expected_paths: [(&str, ModelDirFn); 10] = [
        (
            crate::providers::asr::gipformer::assets::DIRECTORY,
            crate::providers::asr::gipformer::assets::model_dir,
        ),
        (
            crate::providers::asr::sensevoice::assets::DIRECTORY,
            crate::providers::asr::sensevoice::assets::model_dir,
        ),
        (
            crate::providers::asr::zipformer::assets::DIRECTORY,
            crate::providers::asr::zipformer::assets::model_dir,
        ),
        (
            crate::providers::vad::silero::assets::DIRECTORY,
            crate::providers::vad::silero::assets::model_dir,
        ),
        (
            crate::providers::tts::bambu::assets::DIRECTORY,
            crate::providers::tts::bambu::assets::model_dir,
        ),
        (
            crate::providers::tts::kokoro_vi::assets::DIRECTORY,
            crate::providers::tts::kokoro_vi::assets::model_dir,
        ),
        (
            crate::providers::tts::kokoro_vi_lite::assets::DIRECTORY,
            crate::providers::tts::kokoro_vi_lite::assets::model_dir,
        ),
        (
            crate::providers::tts::vieneu::assets::DIRECTORY,
            crate::providers::tts::vieneu::assets::model_dir,
        ),
        (
            crate::providers::tts::vifasttts::assets::DIRECTORY,
            crate::providers::tts::vifasttts::assets::model_dir,
        ),
        (
            crate::providers::tts::zerotts::assets::DIRECTORY,
            crate::providers::tts::zerotts::assets::model_dir,
        ),
    ];
    let mut checked = vec![false; expected_paths.len()];

    for descriptor in registry.list(None) {
        if let Some(local) = registry.local(descriptor.adapter) {
            let (index, (directory, model_dir)) = expected_paths
                .iter()
                .enumerate()
                .find(|(_, (directory, _))| *directory == local.assets.directory())
                .unwrap_or_else(|| panic!("unhandled local asset manager: {}", descriptor.adapter));
            assert_eq!(root.join(directory), model_dir(), "{}", descriptor.adapter,);
            assert!(!checked[index], "duplicate asset directory: {directory}");
            checked[index] = true;
        }
    }

    assert!(checked.into_iter().all(|was_checked| was_checked));

    let speaker =
        crate::providers::local_runtime::local_registration(crate::providers::speaker::ADAPTER_ID)
            .expect("Speaker must be available through the local registration fallback");
    assert_eq!(
        root.join(speaker.assets.directory()),
        crate::providers::speaker::assets::model_dir()
    );
}
