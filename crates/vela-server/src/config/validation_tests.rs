use super::*;

/// A configuration that parses, so a test can be about the database section and nothing else.
fn config(extra: &str) -> AppConfig {
    toml::from_str(&format!(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"

[database]
url = "sqlite://data/vela.db"
{extra}
"#
    ))
    .expect("the minimal configuration parses")
}

#[test]
fn device_push_is_off_by_default_and_rejects_enabling_without_required_fields() {
    assert!(validate_device_push(&config("")).is_ok());
    let complete = "[device_push]\nenabled = true\nendpoint = \"device.example:8883\"\nbroker_url = \"mqtts://broker.example:8883\"\nbroker_username = \"vela-server\"\nbroker_password = \"service-pass\"\nclient_username = \"vela-device\"\nclient_password = \"client-pass\"\n";
    assert!(validate_device_push(&config(complete)).is_ok());

    for key in [
        "endpoint",
        "broker_url",
        "broker_username",
        "broker_password",
        "client_username",
        "client_password",
    ] {
        let source = complete
            .lines()
            .filter(|line| !line.starts_with(&format!("{key} =")))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            validate_device_push(&config(&source)).is_err(),
            "{key} must be required"
        );
    }
}

#[test]
fn device_push_presence_interval_defaults_to_sixty_and_allows_zero_or_at_least_fifteen() {
    assert_eq!(config("").device_push.presence_interval_seconds, 60);
    let with_interval = |interval: u32| {
        config(&format!(
            "[device_push]\nenabled = true\nendpoint = \"device.example:8883\"\nbroker_url = \"mqtt://broker.example:1883\"\nbroker_username = \"vela-server\"\nbroker_password = \"service-pass\"\nclient_username = \"vela-device\"\nclient_password = \"client-pass\"\npresence_interval_seconds = {interval}"
        ))
    };
    assert!(validate_device_push(&with_interval(0)).is_ok());
    assert!(validate_device_push(&with_interval(15)).is_ok());
    assert!(validate_device_push(&with_interval(60)).is_ok());
    for interval in 1..15 {
        assert!(validate_device_push(&with_interval(interval)).is_err());
    }
}

#[test]
fn device_push_broker_url_accepts_supported_schemes_and_requires_a_port() {
    for (input, host, port, tls) in [
        ("mqtt://broker.example:1883", "broker.example", 1883, false),
        ("mqtts://broker.example:8883", "broker.example", 8883, true),
        ("broker.example:1883", "broker.example", 1883, false),
        ("mqtt://broker.example:1883/", "broker.example", 1883, false),
    ] {
        let parsed = crate::config::parse_device_push_broker_url(input).unwrap();
        assert_eq!(parsed.host, host);
        assert_eq!(parsed.port, port);
        assert_eq!(parsed.tls, tls);
    }

    for input in [
        "http://broker.example:1883",
        "broker.example",
        "mqtt://broker.example",
    ] {
        assert!(
            crate::config::parse_device_push_broker_url(input).is_err(),
            "{input}"
        );
    }
}

#[test]
fn device_push_password_environment_values_override_toml_only_when_nonempty() {
    let mut parsed = config(
        "[device_push]\nbroker_password = \"toml-broker\"\nclient_password = \"toml-client\"",
    );
    apply_device_push_password_overrides(
        &mut parsed.device_push,
        Some("env-broker".to_owned()),
        Some("   ".to_owned()),
    );
    assert_eq!(parsed.device_push.broker_password.expose(), "env-broker");
    assert_eq!(parsed.device_push.client_password.expose(), "toml-client");
}

#[test]
fn device_push_rejects_the_removed_hmac_secret_key() {
    let result: Result<crate::config::DevicePushConfig, _> =
        toml::from_str("secret = \"legacy-secret\"");
    assert!(result.is_err());
}

#[test]
fn device_push_rejects_duplicate_logins_and_invalid_web_endpoints() {
    let valid = "[device_push]\nenabled = true\nendpoint = \"device.example:8883\"\nbroker_url = \"mqtt://broker.example:1883\"\nbroker_username = \"vela-server\"\nbroker_password = \"service-pass\"\nclient_username = \"vela-device\"\nclient_password = \"client-pass\"\n";
    assert!(
        validate_device_push(&config(&format!("{valid}web_endpoint = \"/mqtt-ws\"\n"))).is_ok()
    );
    assert!(
        validate_device_push(&config(&valid.replace(
            "client_username = \"vela-device\"",
            "client_username = \"vela-server\"",
        )))
        .is_err()
    );
    assert!(
        validate_device_push(&config(&valid.replace(
            "client_username = \"vela-device\"",
            "client_username = \" vela-server \"",
        )))
        .is_err()
    );
    for endpoint in [
        "/mqtt-ws",
        "ws://broker.example:9001/mqtt",
        "wss://broker.example:8884/mqtt",
    ] {
        assert!(
            validate_device_push(&config(&format!("{valid}web_endpoint = \"{endpoint}\"\n")))
                .is_ok()
        );
    }
    for endpoint in [
        "mqtt://broker.example:1883",
        "https://broker.example/mqtt",
        "relative",
    ] {
        assert!(
            validate_device_push(&config(&format!("{valid}web_endpoint = \"{endpoint}\"\n")))
                .is_err()
        );
    }
}

#[test]
fn provider_health_schedule_defaults_and_rejects_invalid_or_inconsistent_durations() {
    let defaults = config("");
    assert!(validate_provider_health(&defaults.provider_health).is_ok());
    assert_eq!(
        defaults.provider_health.used_interval().unwrap().as_secs(),
        300
    );
    assert_eq!(
        defaults.provider_health.stale_after().unwrap().as_secs(),
        900
    );
    assert_eq!(
        defaults.provider_health.usage_window().unwrap().as_secs(),
        86_400
    );

    let invalid = config("[provider_health]\nused_interval = \"soon\"");
    assert!(validate_provider_health(&invalid.provider_health).is_err());

    let inconsistent = config("[provider_health]\nused_interval = \"10m\"\nstale_after = \"5m\"");
    assert!(validate_provider_health(&inconsistent.provider_health).is_err());
}

#[test]
fn memory_section_defaults_to_off_with_the_specified_limits() {
    let memory = config("").memory;
    assert!(!memory.enabled);
    assert_eq!(memory.vault_dir, std::path::Path::new("data/memory-vault"));
    assert_eq!(memory.voice_summary_max_bytes, 4_000);
    assert_eq!(memory.max_facts_per_scope, 500);
    assert_eq!(memory.max_fact_body_chars, 2_000);
}

#[test]
fn wiki_sync_defaults_off_for_existing_configs_without_the_section() {
    let wiki = config("").wiki;
    assert!(!wiki.sync.enabled);
    assert_eq!(wiki.sync.interval_min, 5);
    assert_eq!(wiki.sync.debounce_sec, 30);
}

#[test]
fn wiki_sync_rejects_credentials_and_missing_or_permissive_ssh_keys() {
    let missing_key = config(
        r#"
[wiki.sync]
enabled = true
remote_url = "git@github.com:owner/repo.git"
"#,
    );
    assert!(!missing_key.wiki.sync.valid());

    let credential_remote = config(
        r#"
[wiki.sync]
enabled = true
remote_url = "https://user:token@example.com/repo.git"
ssh_key_path = "/tmp/key"
known_hosts_path = "/tmp/known_hosts"
"#,
    );
    assert!(!credential_remote.wiki.sync.valid());

    let dir = std::env::temp_dir().join(format!("wiki-sync-config-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = dir.join("deploy-key");
    let known_hosts = dir.join("known_hosts");
    std::fs::write(&key, "private key fixture").unwrap();
    std::fs::write(&known_hosts, "github.com ssh-ed25519 fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    let permissive_key = config(&format!(
        "[wiki.sync]\nenabled = true\nremote_url = \"git@github.com:owner/repo.git\"\nssh_key_path = {:?}\nknown_hosts_path = {:?}\n",
        key, known_hosts
    ));
    #[cfg(unix)]
    assert!(!permissive_key.wiki.sync.valid());
    #[cfg(not(unix))]
    assert!(permissive_key.wiki.sync.valid());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let private_key = config(&format!(
        "[wiki.sync]\nenabled = true\nremote_url = \"git@github.com:owner/repo.git\"\nssh_key_path = {:?}\nknown_hosts_path = {:?}\n",
        key, known_hosts
    ));
    assert!(private_key.wiki.sync.valid());
    let mapped = private_key.wiki.sync.to_sync_config();
    assert_eq!(mapped.max_file_bytes, 50 * 1024 * 1024);
    assert_eq!(mapped.branch, "main");
    let (mapped_key, mapped_hosts) = private_key.wiki.sync.ssh_paths();
    assert!(mapped_key.is_absolute() && mapped_hosts.is_absolute());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn memory_section_rejects_zero_limits_even_while_disabled() {
    for field in [
        "voice_summary_max_bytes",
        "max_facts_per_scope",
        "max_fact_body_chars",
    ] {
        let error = config(&format!("[memory]\n{field} = 0"))
            .validate()
            .expect_err(field);
        assert!(error.to_string().contains("Memory"), "{field}: {error}");
    }
}

#[test]
fn capture_and_retention_bounds_are_checked_before_a_listener_binds() {
    assert!(validate_database(&config("")).is_ok());

    assert!(
        validate_database(&config(
            r#"
[database.history]
enabled = true
"#
        ))
        .is_ok(),
        "the opt-in is accepted with the documented defaults"
    );
    assert!(
        validate_database(&config(
            r#"
[database.history]
retention_days = 0
"#
        ))
        .is_err(),
        "an archive with no retention window is not a retention policy"
    );
    assert!(
        validate_database(&config(
            r#"
[database.history]
retention_days = 366
"#
        ))
        .is_err()
    );
    assert!(
        validate_database(&config(
            r#"
[database.history]
queue_capacity = 0
"#
        ))
        .is_err(),
        "a zero-capacity hand-off could only ever drop every record"
    );
}

#[test]
fn retention_is_bounded_whether_or_not_capture_is_on() {
    let mut capture_off = config(
        r#"
[database.history]
enabled = false
retention_days = 0
"#,
    );
    assert!(
        validate_database(&capture_off).is_err(),
        "turning capture off must not make retention unbounded either"
    );
    capture_off.database.history.retention_days = 30;
    assert!(validate_database(&capture_off).is_ok());
}

#[test]
fn speaker_recognition_bounds_are_enforced() {
    assert!(validate_speaker_recognition(&config("")).is_ok());
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition]
max_speakers = 0
"#
        ))
        .is_err()
    );
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition.enrollment]
min_samples = 5
max_samples = 3
"#
        ))
        .is_err()
    );
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition.enrollment]
min_clip_ms = 10_000
max_clip_ms = 5_000
"#
        ))
        .is_err()
    );
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition.enrollment]
ttl_ms = 1_000
"#
        ))
        .is_err()
    );
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition.observe]
min_clip_ms = 500
"#
        ))
        .is_err()
    );
    assert!(
        validate_speaker_recognition(&config(
            r#"
[speaker_recognition.observe]
join_timeout_ms = 0
"#
        ))
        .is_err()
    );
}

#[test]
fn onnx_runtime_library_adapts_to_host_os_when_sibling_exists() {
    let dir = std::env::temp_dir().join(format!("voice-onnx-resolve-{}", uuid::Uuid::new_v4()));
    let ort_dir = dir.join("runtime/onnxruntime");
    fs::create_dir_all(&ort_dir).unwrap();
    let (foreign, native) = if cfg!(target_os = "macos") {
        ("libonnxruntime.so", "libonnxruntime.dylib")
    } else {
        ("libonnxruntime.dylib", "libonnxruntime.so")
    };
    fs::write(ort_dir.join(native), b"stub").unwrap();
    let mut parsed = config(&format!(
        r#"
[runtime.onnx]
library = "runtime/onnxruntime/{foreign}"
"#
    ));
    parsed
        .resolve_environment(&dir.join("config.toml"))
        .unwrap();
    assert_eq!(
        parsed.runtime.onnx.library,
        std::path::PathBuf::from(format!("runtime/onnxruntime/{native}"))
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_legacy_llm_gateway_instance_stops_startup_and_names_the_instance() {
    let error = reject_legacy_llm_instances(
        r#"
[providers.llm.instances.mu_legacy]
adapter = "llm_gateway"
model = "gpt-5.3-codex"
"#,
    )
    .expect_err("the legacy adapter is refused");
    let message = error.to_string();
    assert!(message.contains("mu_legacy"), "{message}");
    assert!(message.contains("llm_gateway_models"), "{message}");
}

#[test]
fn a_plain_openai_instance_passes_the_legacy_check() {
    reject_legacy_llm_instances(
        r#"
[providers.llm.instances.openai_primary]
adapter = "openai"
model = "gpt-4o-mini"
"#,
    )
    .expect("a plain openai instance is not legacy");
}

#[test]
fn a_server_config_that_still_declares_providers_is_refused_with_a_fix() {
    assert!(reject_file_providers("[server]\nbind = \"127.0.0.1:0\"\n").is_ok());
    for section in ["providers.llm.instances.primary", "provider_defaults"] {
        let error = reject_file_providers(&format!("[{section}]\n"))
            .expect_err("provider sections are no longer read from the server config");
        let message = error.to_string();
        assert!(message.contains("Admin web"), "{message}");
    }
}

#[test]
fn benchmark_defaults_must_name_a_declared_instance() {
    let config = config("");
    assert!(validate_providers(&config, &DeclaredProviders::default()).is_ok());
    let declared: DeclaredProviders =
        toml::from_str("[provider_defaults]\nllm = \"missing\"\n").expect("declared providers");
    assert!(validate_providers(&config, &declared).is_err());
}

#[test]
fn the_server_validates_runtime_settings_without_declared_providers() {
    assert!(validate_runtime(&config("")).is_ok());
    let insecure = config("[runtime.edge_tts]\nws_url = \"ws://speech.example/edge\"\n");
    assert!(validate_runtime(&insecure).is_err());
}

#[test]
fn the_orchestrator_section_rejects_llm_connection_keys() {
    for key in ["endpoint", "api_key", "model"] {
        let raw = format!("{key} = \"x\"");
        assert!(
            toml::from_str::<crate::config::OrchestratorSectionConfig>(&raw).is_err(),
            "{key}"
        );
    }
}
