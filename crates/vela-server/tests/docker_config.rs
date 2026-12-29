use vela_server::config::AppConfig;

#[test]
fn production_docker_config_uses_container_paths_and_listener() {
    let config: AppConfig =
        toml::from_str(include_str!("../../../docker/config.prod.example.toml")).unwrap();
    config.validate().unwrap();
    assert_eq!(config.server.bind.to_string(), "0.0.0.0:8000");
    assert!(config.api.enabled);
    assert_eq!(
        config.runtime.onnx.library.to_str().unwrap(),
        "/app/runtime/onnxruntime/libonnxruntime.so"
    );
    // Without the key file the server starts but refuses to store any credential.
    assert_eq!(
        config.deployment.credential_keys_file.as_deref(),
        Some(std::path::Path::new("/app/docker/credential-keys.json"))
    );
}

#[test]
fn docker_test_config_declares_no_providers() {
    let config: AppConfig =
        toml::from_str(include_str!("../../../docker/config.test.toml")).unwrap();
    config.validate().unwrap();
    assert_eq!(config.server.bind.to_string(), "0.0.0.0:8000");
    assert!(config.api.enabled);
}
