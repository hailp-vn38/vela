use serde_json::json;
use vela_server::{
    config::{BambuOnnxConfig, TtsInstanceConfig},
    database::provider_config,
    providers::{
        compiled_provider_adapter_registry,
        tts::{
            TtsDiagnosticRequest, TtsError, TtsProvider, TtsSelection, TtsSynthesisRequest,
            bambu::{
                ConfiguredBambu,
                assets::{BambuAssets, VOICES, resolve_assets_from},
            },
        },
    },
};

#[test]
fn bambu_selection_is_typed_registered_and_credential_free() {
    let instance: TtsInstanceConfig = toml::from_str(
        r#"
adapter = "bambu_onnx"
voice = "vi_nam7_nam"
language = "vi-VN"
speed_percent = 100
preload = true
"#,
    )
    .unwrap();
    assert_eq!(instance.adapter(), "bambu_onnx");
    assert!(instance.preload());
    assert!(
        compiled_provider_adapter_registry()
            .tts_factory(instance.adapter())
            .is_ok()
    );
    let registration = compiled_provider_adapter_registry()
        .registration(instance.adapter())
        .unwrap();
    assert!(registration.local.is_some());
    assert_eq!(registration.descriptor.capabilities.streaming, Some(false));
    assert_eq!(
        registration
            .descriptor
            .capabilities
            .provider_output_sample_rates,
        Some(&[24_000][..])
    );
    assert_eq!(
        registration.descriptor.capabilities.voices.map(<[_]>::len),
        Some(VOICES.len())
    );

    let canonical =
        provider_config::validate(instance.adapter(), &json!({"voice": "vi_nu2_bac"})).unwrap();
    let value: serde_json::Value = serde_json::from_str(&canonical).unwrap();
    assert_eq!(value["language"], "vi-VN");
    assert_eq!(value["speed_percent"], 100);

    for invalid in [
        json!({"voice": "diem_trinh"}),
        json!({"voice": "vi_nu2_bac", "language": "en-US"}),
        json!({"voice": "vi_nu2_bac", "speed_percent": 49}),
        json!({"voice": "vi_nu2_bac", "speed_percent": 201}),
        json!({"voice": "vi_nu2_bac", "api_key": "secret"}),
        json!({"voice": "vi_nu2_bac", "num_threads": 4}),
        json!({"voice": "vi_nu2_bac", "model": "other"}),
    ] {
        assert!(provider_config::validate(instance.adapter(), &invalid).is_err());
    }

    assert!(BambuOnnxConfig::default().valid_selection());
}

#[test]
fn bambu_runtime_plan_excludes_preload_and_separates_speeds() {
    let planner = compiled_provider_adapter_registry()
        .local("bambu_onnx")
        .expect("compiled Bambu planner")
        .planner;
    let plan = |speed_percent: u16, preload: bool| {
        planner
            .physical_plan(json!({
                "model": "bambu_breeze_v1",
                "num_threads": 4,
                "voice": "vi_nu2_bac",
                "language": "vi-VN",
                "speed_percent": speed_percent,
                "preload": preload,
            }))
            .unwrap()
    };
    let key = |plan: vela_server::services::provider_runtime::LocalRuntimePlan| {
        plan.resource_key("artifact", [1; 32], 4, 1).unwrap()
    };

    assert_eq!(key(plan(100, false)), key(plan(100, true)));
    assert_ne!(key(plan(100, false)), key(plan(120, false)));
}

fn temp_assets(name: &str) -> BambuAssets {
    let root = std::env::temp_dir().join(format!("bambu-test-{name}-{}", std::process::id()));
    std::fs::create_dir_all(root.join("voices")).unwrap();
    BambuAssets {
        bert: root.join("bambu_bert.onnx"),
        synth: root.join("bambu_synth.onnx"),
        kokoro_config: root.join("kokoro_config.json"),
        symbols: root.join("symbols_v3.json"),
        g2p_dictionary: root.join("sea_g2p.bin"),
        root,
    }
}

fn load(assets: &BambuAssets) -> Result<ConfiguredBambu, TtsError> {
    ConfiguredBambu::load(
        &BambuOnnxConfig::default(),
        &Default::default(),
        assets.clone(),
    )
}

#[test]
fn bambu_provider_rejects_missing_artifacts_bad_voices_and_unknown_selections() {
    let assets = temp_assets("load");
    assert!(matches!(
        load(&assets),
        Err(TtsError::IncompatibleContract(_))
    ));

    std::fs::write(&assets.bert, b"graph").unwrap();
    std::fs::write(&assets.synth, b"graph").unwrap();
    std::fs::write(&assets.g2p_dictionary, b"dictionary").unwrap();
    for voice in VOICES {
        ndarray_npy::write_npy(assets.voice(voice.id), &ndarray::Array1::<f32>::zeros(128))
            .unwrap();
    }
    // A voice that is not a 256-value style vector.
    assert!(matches!(
        load(&assets),
        Err(TtsError::IncompatibleContract(_))
    ));

    for voice in VOICES {
        ndarray_npy::write_npy(assets.voice(voice.id), &ndarray::Array1::<f32>::zeros(256))
            .unwrap();
    }
    let provider = load(&assets).expect("factory state loads without opening the graphs");
    assert_eq!(provider.adapter(), "bambu_onnx");

    let request = |voice: Option<&str>, language: Option<&str>| TtsDiagnosticRequest {
        text: "Xin chào.".into(),
        voice: voice.map(Into::into),
        language: language.map(Into::into),
    };
    assert!(provider.validate_diagnostic(&request(None, None)).is_ok());
    assert!(
        provider
            .validate_diagnostic(&request(Some("vi_nam8_nam"), None))
            .is_ok()
    );
    assert!(matches!(
        provider.validate_diagnostic(&request(Some("diem_trinh"), None)),
        Err(TtsError::UnsupportedVoice(_))
    ));
    assert!(matches!(
        provider.validate_diagnostic(&request(None, Some("en-US"))),
        Err(TtsError::UnsupportedLanguage(_))
    ));

    let _ = std::fs::remove_dir_all(&assets.root);
}

#[test]
#[ignore = "requires models/TTS/bambu and runtime/onnxruntime local assets"]
fn bambu_loads_local_model_and_synthesizes_northern_and_southern_voices_at_24khz() {
    use std::path::PathBuf;
    use vela_server::config::{OnnxRuntimeConfig, RuntimeConfig};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/TTS/bambu");
    let runtime_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime");
    let provider = ConfiguredBambu::load(
        &BambuOnnxConfig {
            num_threads: 4,
            ..Default::default()
        },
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
        resolve_assets_from(&root).expect("resolve local Bambu assets"),
    )
    .expect("load prepared local Bambu provider");

    let default_text =
        "Xin chào bạn, hôm nay thời tiết rất đẹp. Giá vàng tăng 1,5% trong phiên sáng nay.";
    // Set BAMBU_TEXT (with BAMBU_WAV_DIR) to listen to any other line.
    let override_text = std::env::var("BAMBU_TEXT").ok();
    let text = override_text.as_deref().unwrap_or(default_text);
    let mut worker = provider.open_worker().unwrap();
    worker.warmup().expect("warm up the retained worker");
    for voice in ["vi_nu2_bac", "vi_nam7_nam"] {
        let mut samples = Vec::new();
        let started = std::time::Instant::now();
        worker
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
            .expect("synthesize two Vietnamese sentences");
        let seconds = samples.len() as f32 / 24_000.0;
        eprintln!(
            "{voice}: {seconds:.2}s of audio in {:.2}s",
            started.elapsed().as_secs_f32()
        );
        assert!(samples.iter().all(|sample| sample.is_finite()));
        assert!(samples.iter().any(|sample| sample.abs() > 0.01));
        if let Ok(dir) = std::env::var("BAMBU_WAV_DIR") {
            write_wav(&PathBuf::from(dir).join(format!("{voice}.wav")), &samples);
        }
        // Two sentences of speech, not a click or a runaway.
        assert!(override_text.is_some() || (3.0..20.0).contains(&seconds));
    }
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
