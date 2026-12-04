use super::harness::*;

const MIB: u64 = 1024 * 1024;

fn remote_provider(key: &str) -> DesiredProvider {
    DesiredProvider {
        id: 1,
        key: key.into(),
        kind: "llm".into(),
        adapter: "openai".into(),
        revision: 1,
        config_json: "{}".into(),
        secret_ref: None,
    }
}

#[test]
fn m7_configured_estimate_wins() {
    let factory = zerotts_factory_with(
        |_| {},
        HashMap::from([("zerotts_onnx".into(), 123 * MIB)]),
    );
    let profile = factory
        .memory_profile(&zerotts_provider(1, "a", "maichi", "stream"))
        .unwrap();
    assert_eq!(profile.configured_bytes, Some(123 * MIB));
    assert_eq!(profile.estimate_bytes(), 123 * MIB);
}

#[test]
fn local_adapter_without_config_row_defaults_to_per_replica_estimate_times_physical_capacity() {
    let factory = zerotts_factory_with(|_| {}, HashMap::new());
    let row = zerotts_provider(1, "a", "maichi", "stream");
    let physical = factory.physical_capacity(&row).unwrap() as u64;
    assert_eq!(physical, 2, "default ZeroTTS pool is two workers");
    let profile = factory.memory_profile(&row).unwrap();
    assert_eq!(profile.configured_bytes, None);
    // 2 GiB per replica for ZeroTTS.
    assert_eq!(profile.default_bytes, 2048 * MIB * 2);
    assert_eq!(profile.estimate_bytes(), 4096 * MIB);
}

#[test]
fn m9_remote_adapter_has_no_fingerprint() {
    let factory = zerotts_factory_with(|_| {}, HashMap::new());
    let profile = factory.memory_profile(&remote_provider("r")).unwrap();
    assert_eq!(profile.fingerprint, None);
    assert_eq!(profile.estimate_bytes(), 64 * MIB);
}

#[test]
fn fingerprint_tracks_threads_and_physical_capacity_but_not_provider_key() {
    let fingerprint = |mutate: fn(&mut AppConfig), key: &str| {
        zerotts_factory_with(mutate, HashMap::new())
            .memory_profile(&zerotts_provider(1, key, "maichi", "stream"))
            .unwrap()
            .fingerprint
            .expect("local adapter has a fingerprint")
    };
    let base = fingerprint(|_| {}, "a");
    assert_eq!(base.len(), 64);
    assert!(base.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(base, fingerprint(|_| {}, "other-key"));
    assert_ne!(
        base,
        fingerprint(
            |cfg| {
                cfg.runtime.onnx.threads.insert("zerotts_onnx".into(), 3);
            },
            "a"
        )
    );
    assert_ne!(base, fingerprint(|cfg| cfg.workers.tts.max_workers = 4, "a"));
}

#[test]
fn local_adapter_outside_deployment_config_is_refused() {
    let factory = zerotts_factory_with(|_| {}, HashMap::new());
    let mut row = zerotts_provider(1, "a", "maichi", "stream");
    row.kind = "asr".into();
    row.adapter = "gipformer_sherpa_offline".into();
    row.config_json = "{}".into();
    assert!(matches!(
        factory.memory_profile(&row),
        Err(RuntimeError::Configuration)
    ));
}

#[test]
fn every_compiled_local_adapter_declares_a_default_estimate() {
    for (adapter, local) in compiled_provider_adapter_registry().local_adapters() {
        assert!(local.default_peak_bytes_per_replica > 0, "{adapter}");
    }
}

#[test]
fn provider_runtime_config_without_estimate_table_parses_and_validates() {
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../config.example.toml");
    let mut config = AppConfig::parse_and_resolve(path).expect("checkout example config valid");
    let runtime: ProviderRuntimeConfig = toml::from_str(
        r#"
max_parallel_loads=1
max_pending_loads=8
max_waiters=64
max_resources=16
max_version_entries=128
admission_timeout_ms=5000
failure_cooldown_ms=1000
idle_ttl_ms=600000
"#,
    )
    .unwrap();
    assert!(runtime.estimated_peak_bytes.is_empty());
    config.provider_runtime = Some(runtime);
    config.validate().unwrap();
}
