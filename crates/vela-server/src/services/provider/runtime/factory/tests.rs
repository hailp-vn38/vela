use std::sync::{Arc, Mutex};

use super::{OwnedRuntimeResource, RuntimeResource, tts_binding};
use crate::{
    database::DesiredProvider,
    providers::{LoadedVad, RuntimeCatalog, VadError, VadProvider, VadSession},
    workers::{ProviderRuntimeAdmission, VadWorkerRuntime, WorkerRuntimeConfig},
};

struct TestVad;

impl VadProvider for TestVad {
    fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
        Err(VadError::Failed(
            "test provider does not open native sessions".into(),
        ))
    }

    fn adapter(&self) -> &'static str {
        "silero_onnx"
    }
}

#[test]
fn shared_silero_resource_materializes_snapshot_endpoint_policy() {
    let mut catalog = RuntimeCatalog::default();
    catalog.vad.insert(
        "owner".into(),
        LoadedVad {
            runtime: Arc::new(
                VadWorkerRuntime::on_demand(Arc::new(TestVad), WorkerRuntimeConfig::default())
                    .expect("valid test worker runtime configuration"),
            ),
            segmenter: Default::default(),
            pre_roll_samples: 0,
        },
    );
    let resource = OwnedRuntimeResource {
        readiness: Default::default(),
        physical_admission: ProviderRuntimeAdmission::new(8, 1),
        resource_key: None,
        health_flags: Vec::new(),
        catalog: Mutex::new(Some(catalog)),
        capabilities: None,
        timings: Default::default(),
    };
    let snapshot = DesiredProvider {
        id: 0,
        key: "logical-vad".into(),
        kind: "vad".into(),
        adapter: "silero_onnx".into(),
        revision: 1,
        config_json: r#"{"speech_threshold":0.7,"exit_threshold":0.4,"min_speech_ms":250,"end_silence_ms":800,"pre_roll_ms":100}"#.into(),
        secret_ref: None,
    };

    let view = resource
        .runtimes_for(&snapshot, ProviderRuntimeAdmission::new(8, 1))
        .expect("valid logical VAD view");
    let loaded = &view.vad["logical-vad"];
    assert_eq!(loaded.segmenter.speech_threshold, 0.7);
    assert_eq!(loaded.segmenter.exit_threshold, 0.4);
    assert_eq!(loaded.segmenter.min_speech_samples, 4_000);
    assert_eq!(loaded.segmenter.end_silence_samples, 12_800);
    assert_eq!(loaded.pre_roll_samples, 1_600);
}

#[test]
fn a_shared_zerotts_runtime_rebinds_voice_without_changing_physical_state() {
    // Template A and Template B share one resident ZeroTTS runtime, so the only thing that may
    // differ between their logical views is the voice binding itself.
    let snapshot = |voice: &str| DesiredProvider {
        id: 1,
        key: format!("tts-{voice}"),
        kind: "tts".into(),
        adapter: "zerotts_onnx".into(),
        revision: 1,
        config_json: format!(
            r#"{{"voice":"{voice}","language":"vi-VN","delivery_mode":"stream"}}"#
        ),
        secret_ref: None,
    };

    let maichi = tts_binding(&snapshot("maichi")).expect("maichi is a pinned ZeroTTS voice");
    let hamy = tts_binding(&snapshot("hamy")).expect("hamy is a pinned ZeroTTS voice");
    assert_eq!(maichi.voice().unwrap(), "maichi");
    assert_eq!(hamy.voice().unwrap(), "hamy");
    assert_eq!(maichi.language().unwrap(), "vi-VN");

    let unsupported = snapshot("not-a-zerotts-voice");
    assert!(
        tts_binding(&unsupported).is_none(),
        "a logical view must never fall back to a registry default voice"
    );
}

#[test]
fn configured_kokoro_vi_voice_is_bound_to_the_logical_runtime() {
    let snapshot = DesiredProvider {
        id: 1,
        key: "kokoro-provider".into(),
        kind: "tts".into(),
        adapter: "kokoro_vi_onnx".into(),
        revision: 1,
        config_json: r#"{"voice":"mai_linh","language":"vi-VN"}"#.into(),
        secret_ref: None,
    };

    assert_eq!(
        tts_binding(&snapshot),
        Some(crate::providers::TtsSelection::Voice {
            voice: "mai_linh".into(),
            language: "vi-VN".into(),
        })
    );
}

#[test]
fn tts_bindings_retain_each_adapters_configured_selection_behavior() {
    use crate::providers::TtsSelection;

    let cases = vec![
        (
            "vieneu",
            r#"{"voice":"hai_dang","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "hai_dang".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown"}"#,
            None,
            None,
        ),
        (
            "edge_tts",
            r#"{"voice":"vi-VN-HoaiMyNeural","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "vi-VN-HoaiMyNeural".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown","language":"vi-VN"}"#,
            None,
            None,
        ),
        (
            "kokoro_vi_onnx",
            r#"{"voice":"diem_trinh","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "diem_trinh".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown"}"#,
            None,
            None,
        ),
        (
            "kokoro_vi_lite_onnx",
            r#"{"voice":"diem_trinh","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "diem_trinh".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown"}"#,
            None,
            None,
        ),
        (
            "vifasttts_onnx",
            r#"{"voice":"ngoc_huyen","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "ngoc_huyen".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown"}"#,
            None,
            None,
        ),
        (
            "zerotts_onnx",
            r#"{"voice":"maichi","language":"vi-VN"}"#,
            TtsSelection::Voice {
                voice: "maichi".into(),
                language: "vi-VN".into(),
            },
            r#"{"voice":"unknown","language":"vi-VN"}"#,
            None,
            None,
        ),
        (
            "chillaudio_ws",
            r#"{"voice":"BV421_vivn_streaming","language":"vi"}"#,
            TtsSelection::Default,
            r#"{"voice":"unknown"}"#,
            Some(TtsSelection::Default),
            Some(TtsSelection::Default),
        ),
    ];
    #[cfg(feature = "qualification-providers")]
    let cases = {
        let mut cases = cases;
        cases.push((
            "qualification_tts",
            "{}",
            TtsSelection::Default,
            r#"{"voice":"unknown"}"#,
            Some(TtsSelection::Default),
            Some(TtsSelection::Default),
        ));
        cases
    };

    for (adapter, valid, expected, invalid, invalid_result, malformed_result) in cases {
        let snapshot = |config_json: &str| DesiredProvider {
            id: 1,
            key: format!("tts-{adapter}"),
            kind: "tts".into(),
            adapter: adapter.into(),
            revision: 1,
            config_json: config_json.into(),
            secret_ref: None,
        };

        assert_eq!(
            tts_binding(&snapshot(valid)),
            Some(expected),
            "valid binding for {adapter}"
        );
        assert_eq!(
            tts_binding(&snapshot(invalid)),
            invalid_result,
            "invalid selection for {adapter}"
        );
        assert_eq!(
            tts_binding(&snapshot("{")),
            malformed_result,
            "malformed config for {adapter}"
        );
    }
}

#[test]
fn memory_fingerprint_changes_with_asset_revision_and_shared_pool() {
    use super::{MemoryFingerprintInputs, memory_fingerprint};
    let base = MemoryFingerprintInputs {
        adapter: "a",
        model_identity: "m",
        asset_revision: "r1",
        model: None,
        threads: 1,
        physical_capacity: 2,
        shared_pool_threads: None,
    };
    let same = memory_fingerprint(&base);
    assert_eq!(
        same,
        memory_fingerprint(&MemoryFingerprintInputs { ..base })
    );
    let bumped = MemoryFingerprintInputs {
        asset_revision: "r2",
        ..base
    };
    assert_ne!(same, memory_fingerprint(&bumped));
    let pooled = MemoryFingerprintInputs {
        shared_pool_threads: Some(4),
        ..base
    };
    assert_ne!(same, memory_fingerprint(&pooled));
}

#[test]
fn memory_fingerprint_distinguishes_absent_from_empty_model() {
    use super::{MemoryFingerprintInputs, memory_fingerprint};
    let none = MemoryFingerprintInputs {
        adapter: "a",
        model_identity: "m",
        asset_revision: "r",
        model: None,
        threads: 1,
        physical_capacity: 2,
        shared_pool_threads: None,
    };
    let empty = MemoryFingerprintInputs {
        model: Some(""),
        ..none
    };
    assert_ne!(memory_fingerprint(&none), memory_fingerprint(&empty));
}
