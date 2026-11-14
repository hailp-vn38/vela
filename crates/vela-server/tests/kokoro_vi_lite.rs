use serde_json::json;
use vela_server::{
    config::{KokoroViLiteOnnxConfig, TtsInstanceConfig},
    database::provider_config,
    providers::{
        compiled_local_runtime_adapter_registry, compiled_provider_adapter_registry,
        compiled_provider_registry,
        tts::{
            TtsDiagnosticRequest, TtsError, TtsProvider, TtsSelection, TtsSynthesisRequest,
            kokoro_vi_lite::{
                ConfiguredKokoroViLite,
                assets::{KokoroViLiteAssets, resolve_assets_from},
            },
        },
    },
};

#[test]
fn kokoro_vi_lite_selection_is_typed_registered_and_credential_free() {
    let instance: TtsInstanceConfig = toml::from_str(
        r#"
adapter = "kokoro_vi_lite_onnx"
voice = "duc_duy"
language = "vi-VN"
speed_percent = 100
preload = true
"#,
    )
    .unwrap();
    assert_eq!(instance.adapter(), "kokoro_vi_lite_onnx");
    assert!(instance.preload());
    assert!(
        compiled_provider_registry()
            .tts_factory(instance.adapter())
            .is_ok()
    );
    let registration = compiled_provider_adapter_registry()
        .registration(instance.adapter())
        .unwrap();
    assert!(registration.assets.is_some());
    assert_eq!(registration.descriptor.capabilities.streaming, Some(false));
    assert_eq!(
        registration
            .descriptor
            .capabilities
            .provider_output_sample_rates,
        Some(&[24_000][..])
    );

    let canonical =
        provider_config::validate(instance.adapter(), &json!({"voice": "duc_duy"})).unwrap();
    let value: serde_json::Value = serde_json::from_str(&canonical).unwrap();
    assert_eq!(value["language"], "vi-VN");
    assert_eq!(value["speed_percent"], 100);

    for invalid in [
        // A ContextBox voice the Lite graph does not embed.
        json!({"voice": "ngoc_huyen"}),
        json!({"voice": "duc_duy", "language": "en-US"}),
        json!({"voice": "duc_duy", "speed_percent": 49}),
        json!({"voice": "duc_duy", "speed_percent": 201}),
        json!({"voice": "duc_duy", "api_key": "secret"}),
        json!({"voice": "duc_duy", "num_threads": 4}),
        json!({"voice": "duc_duy", "model": "other"}),
    ] {
        assert!(provider_config::validate(instance.adapter(), &invalid).is_err());
    }

    assert!(KokoroViLiteOnnxConfig::default().valid_selection());
}

#[test]
fn kokoro_vi_lite_runtime_plan_excludes_preload_and_separates_speeds() {
    let planner = compiled_local_runtime_adapter_registry()
        .get("kokoro_vi_lite_onnx")
        .expect("compiled Kokoro Lite planner");
    let plan = |speed_percent: u16, preload: bool| {
        planner
            .physical_plan(json!({
                "model": "kokoro_vi_lite",
                "num_threads": 2,
                "voice": "diem_trinh",
                "language": "vi-VN",
                "speed_percent": speed_percent,
                "preload": preload,
            }))
            .unwrap()
    };
    let key = |plan: vela_server::services::provider_runtime::LocalRuntimePlan| {
        plan.resource_key("artifact", [1; 32], None, 2, 1).unwrap()
    };

    assert_eq!(key(plan(100, false)), key(plan(100, true)));
    assert_ne!(key(plan(100, false)), key(plan(120, false)));
}

#[test]
fn kokoro_vi_lite_provider_rejects_missing_artifacts_and_unknown_selections() {
    let root = std::env::temp_dir().join(format!("kokoro-vi-lite-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let assets = KokoroViLiteAssets {
        model: root.join("kokoro_vi_lite.onnx"),
        config: root.join("config.json"),
        g2p_dictionary: root.join("sea_g2p.bin"),
    };
    let load = |assets: &KokoroViLiteAssets| {
        ConfiguredKokoroViLite::load(
            &KokoroViLiteOnnxConfig::default(),
            &Default::default(),
            assets.clone(),
        )
    };

    assert!(matches!(
        load(&assets),
        Err(TtsError::IncompatibleContract(_))
    ));

    std::fs::write(&assets.model, b"graph").unwrap();
    std::fs::write(&assets.g2p_dictionary, b"dictionary").unwrap();
    std::fs::write(&assets.config, br#"{"vocab": {"a": 43, " ": 16}}"#).unwrap();
    let provider = load(&assets).expect("factory state loads without opening the graph");
    assert_eq!(provider.adapter(), "kokoro_vi_lite_onnx");

    let request = |voice: Option<&str>, language: Option<&str>| TtsDiagnosticRequest {
        text: "Xin chào.".into(),
        voice: voice.map(Into::into),
        language: language.map(Into::into),
    };
    assert!(provider.validate_diagnostic(&request(None, None)).is_ok());
    assert!(
        provider
            .validate_diagnostic(&request(Some("duc_duy"), None))
            .is_ok()
    );
    assert!(matches!(
        provider.validate_diagnostic(&request(Some("ngoc_huyen"), None)),
        Err(TtsError::UnsupportedVoice(_))
    ));
    assert!(matches!(
        provider.validate_diagnostic(&request(None, Some("en-US"))),
        Err(TtsError::UnsupportedLanguage(_))
    ));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "requires models/TTS/kokoro_vi_lite and runtime/onnxruntime local assets"]
fn kokoro_vi_lite_loads_local_model_and_synthesizes_both_voices_at_24khz() {
    use std::path::PathBuf;
    use vela_server::config::{OnnxRuntimeConfig, RuntimeConfig};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/TTS/kokoro_vi_lite");
    let runtime_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime");
    let provider = ConfiguredKokoroViLite::load(
        &KokoroViLiteOnnxConfig::default(),
        &RuntimeConfig {
            onnx: OnnxRuntimeConfig {
                library: runtime_root.join(if cfg!(target_os = "macos") {
                    "onnxruntime/libonnxruntime.dylib"
                } else {
                    "onnxruntime/libonnxruntime.so"
                }),
                ..Default::default()
            },
            ..Default::default()
        },
        resolve_assets_from(&root).expect("resolve local Kokoro Lite assets"),
    )
    .expect("load prepared local Kokoro Lite provider");

    let default_text = "Xin chào bạn, hôm nay thời tiết rất đẹp. Hello, this is a test.";
    // Set KOKORO_VI_LITE_TEXT (with KOKORO_VI_LITE_WAV_DIR) to listen to any other line.
    let override_text = std::env::var("KOKORO_VI_LITE_TEXT").ok();
    let text = override_text.as_deref().unwrap_or(default_text);
    let mut durations = Vec::new();
    for voice in ["diem_trinh", "duc_duy"] {
        let mut samples = Vec::new();
        provider
            .open_worker()
            .unwrap()
            .synthesize(
                &TtsSynthesisRequest {
                    text: text.into(),
                    selection: TtsSelection::Voice {
                        voice: voice.into(),
                        language: "vi-VN".into(),
                    },
                },
                &std::sync::atomic::AtomicBool::new(false),
                &mut |pcm| {
                    assert_eq!(pcm.sample_rate_hz(), 24_000);
                    assert!(!pcm.samples().is_empty() && pcm.samples().len() <= 1_440);
                    samples.extend_from_slice(pcm.samples());
                    Ok(())
                },
            )
            .expect("synthesize a mixed Vietnamese/English utterance");
        assert!(samples.iter().all(|sample| sample.is_finite()));
        assert!(samples.iter().any(|sample| sample.abs() > 0.01));
        if let Ok(dir) = std::env::var("KOKORO_VI_LITE_WAV_DIR") {
            write_wav(&PathBuf::from(dir).join(format!("{voice}.wav")), &samples);
        }
        durations.push(samples.len() as f32 / 24_000.0);
    }
    // A sentence and a half of speech, not a click or a runaway.
    assert!(
        override_text.is_some()
            || durations
                .iter()
                .all(|seconds| (2.0..15.0).contains(seconds))
    );
}

fn write_wav(path: &std::path::Path, samples: &[f32]) {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes())
        .collect();
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&24_000u32.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).expect("write diagnostic WAV");
}
