#![cfg(feature = "qualification-providers")]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use vela_server::{
    benchmark::{AsrFeedMode, BenchmarkErrorCategory, RunPolicy, Target, Workload, prepare},
    providers::compiled_provider_adapter_registry,
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
    config: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "provider-benchmark-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let config = root.join("private-config.toml");
        fs::write(
            &config,
            r#"
[server]
bind = "127.0.0.1:8000"
public_ws_url = "ws://127.0.0.1:8000/voice/v1/"
[provider_defaults]
vad = "test_vad"
asr = "test_asr"
llm = "test_llm"
tts = "test_tts"
[providers.vad.instances.test_vad]
adapter = "qualification_vad"
[providers.asr.instances.test_asr]
adapter = "qualification_asr"
[providers.llm.instances.test_llm]
adapter = "qualification_llm"
[providers.tts.instances.test_tts]
adapter = "qualification_tts"
"#,
        )
        .unwrap();
        Self { root, config }
    }
    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, content).unwrap();
        path
    }
    fn wav(&self, name: &str, samples: usize) -> PathBuf {
        let path = self.root.join(name);
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..samples {
            writer.write_sample(100_i16).unwrap();
        }
        writer.finalize().unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run_target(target: Target, workload_path: &Path, config: &Path) -> serde_json::Value {
    let workload = if matches!(target, Target::TtsProvider | Target::TtsDelivery) {
        Workload::builtin_tts()
    } else {
        Workload::load(target, workload_path).unwrap()
    };
    let prepared = prepare(
        target,
        config,
        workload,
        &compiled_provider_adapter_registry(),
    )
    .unwrap();
    let report = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(prepared.run(RunPolicy::new(0, 2).unwrap()))
        .unwrap();
    serde_json::to_value(report).unwrap()
}

#[test]
fn qualification_targets_produce_private_schema_v2_reports_after_preparation() {
    let fixture = Fixture::new();
    let asr_audio = fixture.wav("asr-private.wav", 1_920);
    let vad_audio = fixture.wav("vad-private.wav", 1_024);
    let asr_workload = fixture.write("asr.json", r#"{"schema_version":1,"workload_version":"asr-test-v1","items":[{"id":"audio-item","path":"asr-private.wav"}]}"#);
    let vad_workload = fixture.write("vad.json", r#"{"schema_version":1,"workload_version":"vad-test-v1","items":[{"id":"audio-item","path":"vad-private.wav"}]}"#);
    let llm_workload = fixture.write("llm.json", r#"{"schema_version":1,"workload_version":"llm-test-v1","items":[{"id":"chat-item","messages":[{"role":"user","content":"private workload prompt"}]}]}"#);
    assert!(asr_audio.exists() && vad_audio.exists());
    let cases = [
        (
            Target::TtsProvider,
            fixture.root.join("unused"),
            "tts_provider",
            "tts-vi-v1",
            "qualification_tts",
        ),
        (
            Target::TtsDelivery,
            fixture.root.join("unused"),
            "tts_delivery",
            "tts-vi-v1",
            "qualification_tts",
        ),
        (
            Target::Asr {
                feed: AsrFeedMode::Burst,
            },
            asr_workload,
            "asr",
            "asr-test-v1",
            "qualification_asr",
        ),
        (
            Target::Vad,
            vad_workload,
            "vad",
            "vad-test-v1",
            "qualification_vad",
        ),
        (
            Target::Llm,
            llm_workload,
            "llm",
            "llm-test-v1",
            "qualification_llm",
        ),
    ];
    for (target, workload_path, target_name, version, adapter) in cases {
        let report = run_target(target, &workload_path, &fixture.config);
        assert_eq!(report["schema_version"], 2);
        assert_eq!(report["status"], "passed");
        assert_eq!(report["target"], target_name);
        assert_eq!(report["workload_version"], version);
        assert_eq!(report["adapter"], adapter);
        assert!(report["cold"]["model_preparation_ms"].is_number());
        assert!(report["cold"]["provider_build_and_readiness_ms"].is_number());
        assert_eq!(report["samples"].as_array().unwrap().len(), 2);
        let expected_item = if target_name.starts_with("tts_") {
            "tts-vi-v1"
        } else if target_name == "llm" {
            "chat-item"
        } else {
            "audio-item"
        };
        assert_eq!(report["samples"][0]["item"], expected_item);
        if target_name.starts_with("tts_") {
            assert!(report["cold"]["worker_open_ms"].is_number());
        }
        let encoded = serde_json::to_string(&report).unwrap();
        assert!(!encoded.contains(&fixture.config.display().to_string()));
        assert!(!encoded.contains(&workload_path.display().to_string()));
        assert!(!encoded.contains("private workload prompt"));
        if target_name == "tts_provider" {
            assert!(!encoded.contains("Xin chào"));
        }
    }
}

#[test]
fn report_sample_ids_redact_url_and_credential_like_workload_ids() {
    let fixture = Fixture::new();
    let unsafe_ids = [
        "/Users/alice/private/report.json",
        "https://service.example/v1?api_key=url-secret-123",
        "sk-credential-like-secret-123",
    ];
    let workload = fixture.write(
        "llm-malicious-id.json",
        &serde_json::json!({
            "schema_version": 1,
            "workload_version": "v1",
            "items": unsafe_ids
                .iter()
                .chain(std::iter::once(&"safe-item"))
                .map(|id| serde_json::json!({
                    "id": id,
                    "messages": [{"role": "user", "content": "safe prompt"}]
                }))
                .collect::<Vec<_>>()
        })
        .to_string(),
    );

    let report = run_target(Target::Llm, &workload, &fixture.config);
    let encoded = serde_json::to_string(&report).unwrap();

    let samples = report["samples"].as_array().unwrap();
    assert_eq!(samples.len(), (unsafe_ids.len() + 1) * 2);
    for (index, unsafe_id) in unsafe_ids.iter().enumerate() {
        assert_eq!(samples[index]["item"], format!("~item-{:04}", index + 1));
        assert!(!encoded.contains(unsafe_id));
    }
    assert_eq!(samples[3]["item"], "safe-item");
    let expected_items = ["~item-0001", "~item-0002", "~item-0003", "safe-item"];
    for (index, sample) in samples.iter().enumerate() {
        assert!(
            sample["item"] == expected_items[index % expected_items.len()],
            "sample {index} lost its workload item correlation"
        );
    }
    assert!(!encoded.contains("url-secret-123"));
    assert!(!encoded.contains("credential-like-secret-123"));
}

#[test]
fn workload_versions_reject_paths_urls_and_credential_like_values() {
    let fixture = Fixture::new();
    for (index, version) in [
        "/Users/alice/private/workload.json",
        "https://service.example/v1?api_key=version-secret",
        "ghp_secret_token_value",
    ]
    .into_iter()
    .enumerate()
    {
        let workload = fixture.write(
            &format!("unsafe-version-{index}.json"),
            &serde_json::json!({
                "schema_version": 1,
                "workload_version": version,
                "items": [{
                    "id": "safe-item",
                    "messages": [{"role": "user", "content": "safe prompt"}]
                }]
            })
            .to_string(),
        );

        let error = Workload::load(Target::Llm, &workload).err().unwrap();
        assert_eq!(error, BenchmarkErrorCategory::Workload);
        assert!(!format!("{error:?}").contains(version));
    }
}

#[test]
fn invalid_config_and_workload_return_stable_categories_without_paths() {
    let fixture = Fixture::new();
    let invalid_config = fixture.write("bad-config.toml", "[invalid");
    let workload_path = fixture.write("llm.json", r#"{"schema_version":1,"workload_version":"v1","items":[{"id":"i","messages":[{"role":"user","content":"safe"}]}]}"#);
    let workload = Workload::load(Target::Llm, &workload_path).unwrap();
    assert_eq!(
        prepare(
            Target::Llm,
            &invalid_config,
            workload,
            &compiled_provider_adapter_registry()
        )
        .err()
        .unwrap(),
        BenchmarkErrorCategory::Config
    );
    let bad_workload = fixture.write("bad-workload.json", "not-json");
    assert_eq!(
        Workload::load(Target::Llm, &bad_workload).err().unwrap(),
        BenchmarkErrorCategory::Workload
    );
}
