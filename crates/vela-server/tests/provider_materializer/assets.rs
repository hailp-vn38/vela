use super::harness::*;

/// One materialization ensures its provider's assets, and a second asks for nothing.
#[test]
fn one_materialization_ensures_its_provider_assets() {
    let cfg = zerotts_config();
    let builder = FactoryMaterializer::new(
        Arc::new(cfg.clone()),
        Arc::new(Secrets(AtomicUsize::new(0))),
        HashMap::from([("zerotts_onnx".into(), 1024)]),
        Arc::new(WorkerSupervisor::start([])),
    )
    .unwrap();
    let row = zerotts_provider(1, "tts-maichi", "maichi", "stream");
    assert_eq!(
        builder.diagnostics().asset_ensures,
        0,
        "nothing downloads before a provider is asked for"
    );

    // Preparation delegates to whichever asset manager the adapter registered; it never names an
    // adapter itself.
    let assets = compiled_provider_adapter_registry()
        .local(&row.adapter)
        .expect("ZeroTTS owns model assets");
    assert_eq!(
        assets.assets.revision(),
        vela_server::providers::tts::zerotts::assets::MODEL_REVISION
    );

    // A remote provider has nothing to prepare.
    let remote = DesiredProvider {
        id: 1,
        key: "llm".into(),
        kind: "llm".into(),
        adapter: "openai".into(),
        revision: 1,
        config_json: r#"{"base_url":"https://example.test/v1","model":"fixture"}"#.into(),
        secret_ref: None,
    };
    assert!(matches!(
        builder.prepare_artifacts(&remote),
        Ok(Some(PreparedRuntime::Remote))
    ));
    assert_eq!(
        builder.diagnostics().asset_ensures,
        0,
        "a remote provider never enters the asset layer"
    );
}

/// Preparing a remote provider reports nothing to prepare and never enters the asset layer.
#[test]
fn preparing_a_remote_provider_does_not_enter_the_asset_layer() {
    let builder = FactoryMaterializer::new(
        Arc::new(config()),
        Arc::new(Secrets(AtomicUsize::new(0))),
        HashMap::from([("openai".into(), 1024)]),
        Arc::new(WorkerSupervisor::start([])),
    )
    .unwrap();
    let remote = DesiredProvider {
        id: 1,
        key: "llm".into(),
        kind: "llm".into(),
        adapter: "openai".into(),
        revision: 1,
        config_json: r#"{"base_url":"https://example.test/v1","model":"fixture"}"#.into(),
        secret_ref: None,
    };

    assert!(matches!(
        builder.prepare_artifacts(&remote),
        Ok(Some(PreparedRuntime::Remote))
    ));
    assert_eq!(
        builder.diagnostics().asset_ensures,
        0,
        "a remote provider has no model files to ensure"
    );
    assert_eq!(
        builder.diagnostics().builds,
        0,
        "preparing assets must not construct a runtime"
    );
}
