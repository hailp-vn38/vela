use super::{AppConfig, DeclaredProviders};
use crate::providers::capacity::{HostBudget, fit_onnx_threads};
use std::{fs, net::IpAddr, path::Path, str::FromStr};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read config: {0}")]
    Read(#[from] std::io::Error),
    #[error("invalid TOML: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Validation(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchmarkTarget {
    AsrProvider,
    LlmProvider,
    TtsProvider,
    TtsDelivery,
    VadProvider,
}

impl AppConfig {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path)?;
        super::moved::reject_moved_keys(&text)?;
        let mut config = Self::parse_and_resolve(path)?;
        fit_onnx_threads(&mut config.runtime.onnx, &text, HostBudget::detect());
        config.validate()?;
        Ok(config)
    }

    pub fn parse_and_resolve(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path)?;
        reject_removed_admin_key(&text)?;
        reject_legacy_llm_instances(&text)?;
        reject_file_providers(&text)?;
        let mut config: Self = toml::from_str(&text)?;
        config.resolve_agent(path)?;
        config.resolve_environment(path)?;
        Ok(config)
    }

    pub(crate) fn resolve_environment(&mut self, config_path: &Path) -> Result<(), ConfigError> {
        if let Some(lib) = std::env::var_os("VOICE_ONNX_RUNTIME_LIB").filter(|v| !v.is_empty()) {
            self.runtime.onnx.library = std::path::PathBuf::from(lib);
        } else if !self.runtime.onnx.library.exists() {
            let native_name = if cfg!(target_os = "macos") {
                "libonnxruntime.dylib"
            } else {
                "libonnxruntime.so"
            };
            if matches!(
                self.runtime
                    .onnx
                    .library
                    .file_name()
                    .and_then(|n| n.to_str()),
                Some("libonnxruntime.dylib" | "libonnxruntime.so")
            ) && self
                .runtime
                .onnx
                .library
                .file_name()
                .and_then(|n| n.to_str())
                != Some(native_name)
            {
                let candidate = self.runtime.onnx.library.with_file_name(native_name);
                let base_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
                if candidate.exists()
                    || (candidate.is_relative() && base_dir.join(&candidate).exists())
                {
                    self.runtime.onnx.library = candidate;
                }
            }
        }
        if let Ok(bind) = std::env::var("VOICE_SERVER_BIND")
            && !bind.trim().is_empty()
        {
            self.server.bind = bind
                .parse()
                .map_err(|_| ConfigError::Validation("invalid VOICE_SERVER_BIND".into()))?;
        }
        if let Ok(ws_url) = std::env::var("VOICE_PUBLIC_WS_URL")
            && !ws_url.trim().is_empty()
        {
            self.server.public_ws_url = url::Url::parse(&ws_url)
                .map_err(|_| ConfigError::Validation("invalid VOICE_PUBLIC_WS_URL".into()))?;
        }
        if let Ok(token) = std::env::var("VOICE_AUTH_TOKEN")
            && !token.is_empty()
        {
            self.auth.token = token;
        }
        if let Ok(enabled) = std::env::var("VOICE_ADMIN_ENABLED")
            && !enabled.trim().is_empty()
        {
            self.api.enabled = match enabled.trim() {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => {
                    return Err(ConfigError::Validation(
                        "invalid VOICE_ADMIN_ENABLED".into(),
                    ));
                }
            };
        }
        if std::env::var_os("VOICE_INFERENCE_API_ENABLED").is_some() {
            tracing::warn!(
                deprecated_env = "VOICE_INFERENCE_API_ENABLED",
                "VOICE_INFERENCE_API_ENABLED is no longer used; turn the Inference API on under System settings on the Admin web"
            );
        }
        if let Ok(secret) = std::env::var("VOICE_ADMIN_JWT_SECRET")
            && !secret.is_empty()
        {
            self.api.jwt_secret = crate::config::SecretString::new(secret);
        }
        apply_device_push_password_overrides(
            &mut self.device_push,
            nonempty_environment_value("VOICE_DEVICE_PUSH_BROKER_PASSWORD"),
            nonempty_environment_value("VOICE_DEVICE_PUSH_CLIENT_PASSWORD"),
        );
        if std::env::var_os("VOICE_DEVICE_PUSH_SECRET").is_some() {
            tracing::warn!(
                deprecated_env = "VOICE_DEVICE_PUSH_SECRET",
                replacement_env =
                    "VOICE_DEVICE_PUSH_BROKER_PASSWORD, VOICE_DEVICE_PUSH_CLIENT_PASSWORD",
                "VOICE_DEVICE_PUSH_SECRET is no longer used; configure broker and client passwords separately"
            );
        }
        if let Ok(db_url) = std::env::var("VOICE_DATABASE_URL")
            && !db_url.trim().is_empty()
        {
            self.database.url = db_url;
        }
        if let Ok(enabled) = std::env::var("VOICE_WIKI_MCP_ENABLED")
            && !enabled.trim().is_empty()
        {
            self.wiki.mcp.enabled = match enabled.trim() {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => {
                    return Err(ConfigError::Validation(
                        "invalid VOICE_WIKI_MCP_ENABLED".into(),
                    ));
                }
            };
        }
        if let Ok(token) = std::env::var("VOICE_WIKI_MCP_TOKEN")
            && !token.is_empty()
        {
            self.wiki.mcp.token = token;
        }
        if let Ok(token) = std::env::var("VOICE_WIKI_MCP_READ_TOKEN")
            && !token.is_empty()
        {
            self.wiki.mcp.read_token = token;
        }
        if let Ok(token) = std::env::var("VOICE_WIKI_MCP_WRITE_TOKEN")
            && !token.is_empty()
        {
            self.wiki.mcp.write_token = token;
        }
        Ok(())
    }

    /// A benchmark config file still declares the providers it measures: the server config and
    /// the `[providers]` and `[provider_defaults]` sections, which only the benchmark reads.
    pub fn load_for_benchmark(
        path: impl AsRef<Path>,
        target: BenchmarkTarget,
    ) -> Result<(Self, DeclaredProviders), ConfigError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path)?;
        reject_removed_admin_key(&text)?;
        reject_legacy_llm_instances(&text)?;
        let mut config: Self = toml::from_str(&text)?;
        let mut declared: DeclaredProviders = toml::from_str(&text)?;
        config.resolve_agent(path)?;
        config.resolve_environment(path)?;
        // The benchmark measures what the server would run with.
        fit_onnx_threads(&mut config.runtime.onnx, &text, HostBudget::detect());
        declared.apply_env_secrets();
        config.validate_for_benchmark(&declared, target)?;
        Ok((config, declared))
    }

    pub fn validate_for_benchmark(
        &self,
        declared: &DeclaredProviders,
        target: BenchmarkTarget,
    ) -> Result<(), ConfigError> {
        validate_deployment(self)?;
        validate_browser(self)?;
        validate_runtime(self)?;
        validate_providers(self, declared)?;
        match target {
            BenchmarkTarget::AsrProvider
            | BenchmarkTarget::LlmProvider
            | BenchmarkTarget::TtsProvider => Ok(()),
            BenchmarkTarget::TtsDelivery => validate_audio(self),
            BenchmarkTarget::VadProvider => Ok(()),
        }
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.orchestrator.valid() {
            return Err(ConfigError::Validation(
                "invalid Orchestrator configuration".into(),
            ));
        }
        if !self.wiki.valid() {
            return Err(ConfigError::Validation("invalid Wiki configuration".into()));
        }
        if !self.memory.valid() {
            return Err(ConfigError::Validation(
                "invalid Memory configuration".into(),
            ));
        }
        validate_transport(self)?;
        validate_audio(self)?;
        validate_capacity(self)?;
        validate_workers(self)?;
        validate_speech_output(self)?;
        validate_deployment(self)?;
        validate_browser(self)?;
        validate_runtime(self)?;
        validate_vision(self)?;
        validate_database(self)?;
        validate_provider_health(&self.provider_health)?;
        validate_admin_api(self)?;
        validate_device_push(self)?;
        validate_speaker_recognition(self)?;
        validate_shutdown(self)?;
        crate::app::mcp_server::validate(self)?;
        let runtime = &self.provider_runtime;
        runtime
            .limits
            .validate()
            .map_err(|_| ConfigError::Validation("invalid provider runtime limits".into()))?;
        if runtime.estimated_peak_bytes.len() > 64
            || runtime.estimated_peak_bytes.values().any(|bytes| {
                *bytes == 0
                    || runtime
                        .limits
                        .max_resident_bytes
                        .is_some_and(|cap| *bytes > cap)
            })
        {
            return Err(ConfigError::Validation(
                "invalid provider runtime measured estimates".into(),
            ));
        }
        Ok(())
    }

    pub fn max_capture_frames(&self) -> usize {
        (self.audio.max_utterance_ms / crate::config::AUDIO_FRAME_MS) as usize
    }
}

/// The checks a System settings section can break, run on the config with the section applied.
pub(super) fn validate_section(
    config: &AppConfig,
    section: super::system_settings::Section,
) -> Result<(), ConfigError> {
    use super::system_settings::Section;
    let invalid = |message: &str| Err(ConfigError::Validation(message.into()));
    match section {
        Section::Conversation => {
            if !(1..=500).contains(&config.llm.max_history_messages)
                || !(256..=100_000).contains(&config.llm.max_tool_result_chars)
                || config.mcp.tool_policy.len() > 64
            {
                return invalid(
                    "history must be 1..=500 messages, a tool result 256..=100000 characters and tool policies at most 64",
                );
            }
            validate_capacity(config)
        }
        Section::Speaker => validate_speaker_recognition(config),
        Section::DeviceEnrollment | Section::History => validate_database(config),
        Section::DevicePush => validate_device_push(config),
        Section::Browser => validate_browser(config),
        Section::Features => {
            if !config.orchestrator.valid() {
                return invalid("invalid Orchestrator configuration");
            }
            if !config.wiki.valid() {
                return invalid("invalid Wiki configuration");
            }
            if !config.memory.valid() {
                return invalid("invalid Memory configuration");
            }
            validate_vision(config)?;
            crate::app::mcp_server::validate(config)
        }
    }
}

fn validate_browser(config: &AppConfig) -> Result<(), ConfigError> {
    config.browser.validate().map_err(ConfigError::Validation)
}

fn apply_provider_env_secret(id: &str, adapter: &str, target: &mut crate::config::SecretString) {
    if let Some(env_name) = crate::database::secrets::provider_secret_env(id, adapter)
        && let Ok(val) = std::env::var(&env_name)
        && !val.trim().is_empty()
    {
        *target = crate::config::SecretString::new(val);
    }
}

fn nonempty_environment_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn apply_device_push_password_overrides(
    config: &mut crate::config::DevicePushConfig,
    broker_password: Option<String>,
    client_password: Option<String>,
) {
    if let Some(password) = broker_password.filter(|value| !value.trim().is_empty()) {
        config.broker_password = crate::config::SecretString::new(password);
    }
    if let Some(password) = client_password.filter(|value| !value.trim().is_empty()) {
        config.client_password = crate::config::SecretString::new(password);
    }
}

/// An `llm` instance of the retired gateway shape stops startup, and the error names it.
fn reject_legacy_llm_instances(text: &str) -> Result<(), ConfigError> {
    super::legacy_llm::legacy_llm_instance_error(text)
        .map_or(Ok(()), |message| Err(ConfigError::Validation(message)))
}

/// The static Admin bearer setting was removed; a config that still carries it must be fixed by
/// hand, and its value is never carried over to the signing secret.
fn reject_removed_admin_key(text: &str) -> Result<(), ConfigError> {
    let removed = toml::from_str::<toml::Table>(text)
        .ok()
        .and_then(|root| root.get("api")?.as_table()?.get("admin_token").cloned())
        .is_some();
    if removed {
        return Err(ConfigError::Validation(
            "api.admin_token was removed: delete it and set api.jwt_secret (at least 32 characters) instead"
                .into(),
        ));
    }
    Ok(())
}

fn validate_admin_api(config: &AppConfig) -> Result<(), ConfigError> {
    let jwt_secret = config.api.jwt_secret.expose().trim();
    if config.api.enabled && jwt_secret.is_empty() {
        return Err(ConfigError::Validation(
            "api.enabled requires api.jwt_secret of at least 32 characters".into(),
        ));
    }
    if !jwt_secret.is_empty() {
        if jwt_secret.chars().count() < 32 {
            return Err(ConfigError::Validation(
                "api.jwt_secret must be at least 32 characters".into(),
            ));
        }
        if jwt_secret == config.auth.token.trim()
            || std::env::var("VOICE_SYSTEM_MCP_JWT_KEY").is_ok_and(|key| key.trim() == jwt_secret)
        {
            return Err(ConfigError::Validation(
                "api.jwt_secret must not reuse auth.token or the System MCP JWT key".into(),
            ));
        }
    }
    if !(1..=2_592_000).contains(&config.api.token_ttl_secs) {
        return Err(ConfigError::Validation(
            "api.token_ttl_secs must be between 1 and 2592000".into(),
        ));
    }
    if !(1..=8).contains(&config.api.mcp_tests.max_concurrency)
        || !(1000..=120_000).contains(&config.api.mcp_tests.timeout_ms)
    {
        return Err(ConfigError::Validation(
            "api.mcp_tests bounds are invalid".into(),
        ));
    }
    if !(1..=8).contains(&config.api.provider_tests.max_concurrency)
        || !(1_000..=120_000).contains(&config.api.provider_tests.timeout_ms)
    {
        return Err(ConfigError::Validation(
            "api.provider_tests bounds are invalid".into(),
        ));
    }
    Ok(())
}

fn validate_speaker_recognition(config: &AppConfig) -> Result<(), ConfigError> {
    let speaker = &config.speaker_recognition;
    if !speaker.similarity_threshold.is_finite()
        || !(0.0..=1.0).contains(&speaker.similarity_threshold)
        || speaker.similarity_threshold == 0.0
        || !(1..=4096).contains(&speaker.max_speakers)
        || !(1..=256).contains(&speaker.max_candidates_per_agent)
    {
        return Err(ConfigError::Validation(
            "speaker_recognition bounds are invalid".into(),
        ));
    }
    let enrollment = &speaker.enrollment;
    if !(500..=60_000).contains(&enrollment.min_clip_ms)
        || !(enrollment.min_clip_ms..=60_000).contains(&enrollment.max_clip_ms)
        || !(250..=60_000).contains(&enrollment.min_speech_ms)
        || enrollment.min_speech_ms > enrollment.max_clip_ms
        || !(1..=256).contains(&enrollment.max_open_enrollments)
        || !(16 * 1024..=4 * 1024 * 1024).contains(&enrollment.max_audio_body_bytes)
    {
        return Err(ConfigError::Validation(
            "speaker_recognition.enrollment bounds are invalid".into(),
        ));
    }
    let observe = &speaker.observe;
    // WS keeps at most 6 seconds of PCM; the extractor needs >=1 second.
    if !(1_000..=6_000).contains(&observe.min_clip_ms)
        || !(250..=6_000).contains(&observe.min_speech_ms)
        || !(1_000..=6_000).contains(&observe.max_window_ms)
        || observe.min_clip_ms > observe.max_window_ms
        || observe.min_speech_ms > observe.max_window_ms
        || !(100..=30_000).contains(&observe.join_timeout_ms)
    {
        return Err(ConfigError::Validation(
            "speaker_recognition.observe bounds are invalid".into(),
        ));
    }
    Ok(())
}

fn validate_device_push(config: &AppConfig) -> Result<(), ConfigError> {
    let push = &config.device_push;
    if push.presence_interval_seconds != 0 && push.presence_interval_seconds < 15 {
        return Err(ConfigError::Validation(
            "device_push.presence_interval_seconds must be 0 or at least 15".into(),
        ));
    }
    if !push.enabled {
        return Ok(());
    }
    if push.endpoint.trim().is_empty()
        || push.broker_url.trim().is_empty()
        || push.broker_username.trim().is_empty()
        || push.broker_password.expose().trim().is_empty()
        || push.client_username.trim().is_empty()
        || push.client_password.expose().trim().is_empty()
    {
        return Err(ConfigError::Validation(
            "device_push.enabled requires endpoint, broker_url, broker_username, broker_password, client_username and client_password".into(),
        ));
    }
    crate::config::parse_device_push_broker_url(&push.broker_url).map_err(|reason| {
        ConfigError::Validation(format!("invalid device_push.broker_url: {reason}"))
    })?;
    if push.client_username.trim() == push.broker_username.trim() {
        return Err(ConfigError::Validation(
            "device_push.client_username must differ from broker_username".into(),
        ));
    }
    let web_endpoint = push.web_endpoint.trim();
    if !(web_endpoint.starts_with('/') && !web_endpoint.starts_with("//")) {
        let parsed = url::Url::parse(web_endpoint).ok();
        if !parsed.as_ref().is_some_and(|url| {
            matches!(url.scheme(), "ws" | "wss")
                && url.host_str().is_some_and(|host| !host.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
        }) {
            return Err(ConfigError::Validation(
                "device_push.web_endpoint must be a same-origin path or absolute ws:// or wss:// URL".into(),
            ));
        }
    }
    if !(10..=3_600).contains(&push.keepalive_seconds) {
        return Err(ConfigError::Validation(
            "device_push.keepalive_seconds must be within 10..=3600".into(),
        ));
    }
    Ok(())
}

fn validate_database(config: &AppConfig) -> Result<(), ConfigError> {
    let database = &config.database;
    if database.devices.auto_register && database.devices.auto_register_agent_key.trim().is_empty()
    {
        return Err(ConfigError::Validation(
            "database.devices.auto_register requires a non-empty auto_register_agent_key".into(),
        ));
    }
    let enrollment = &database.devices.enrollment;
    if enrollment.enabled {
        if !config.api.enabled {
            return Err(ConfigError::Validation(
                "database.devices.enrollment.enabled requires api.enabled".into(),
            ));
        }
        if database.devices.auto_register {
            return Err(ConfigError::Validation(
                "database.devices.enrollment.enabled requires database.devices.auto_register=false"
                    .into(),
            ));
        }
    }
    if !(60..=3_600).contains(&enrollment.code_ttl_seconds)
        || !(enrollment.code_ttl_seconds..=604_800).contains(&enrollment.retention_seconds)
        || !(10..=3_600).contains(&enrollment.cleanup_interval_seconds)
        || !(1..=10_000).contains(&enrollment.max_pending)
        || !(1..=128).contains(&enrollment.ws_max_connections)
        || !(30..=600).contains(&enrollment.ws_timeout_seconds)
        || !(1_000..=10_000).contains(&enrollment.ws_poll_interval_ms)
        || !(30..=300).contains(&enrollment.ws_prompt_repeat_seconds)
        || enrollment.prompt_assets_dir.as_os_str().is_empty()
    {
        return Err(ConfigError::Validation(
            "database.devices.enrollment bounds are invalid".into(),
        ));
    }
    // Retention is a property of the archive rather than of capture, so its bounds hold whether
    // capture is on or off.  `0` is refused alongside an out-of-range value: an unbounded
    // retention is not a retention policy, and there is no "keep forever" in V1.
    if !(1..=365).contains(&database.history.retention_days) {
        return Err(ConfigError::Validation(
            "database.history.retention_days must be 1..=365".into(),
        ));
    }
    if database.history.queue_capacity == 0 || database.history.queue_capacity > 65_536 {
        return Err(ConfigError::Validation(
            "database.history.queue_capacity must be 1..=65536".into(),
        ));
    }
    let has_memory_mode = url::Url::parse(&database.url).is_ok_and(|url| {
        url.query_pairs()
            .any(|(key, value)| key == "mode" && value == "memory")
    });
    if !(1..=32).contains(&database.max_connections)
        || !(1..=30_000).contains(&database.busy_timeout_ms)
        || database.url.contains(":memory:")
        || has_memory_mode
        || !database.url.starts_with("sqlite://")
        || sqlx::sqlite::SqliteConnectOptions::from_str(&database.url).is_err()
    {
        return Err(ConfigError::Validation(
            "database requires a local sqlite URL, 1..=32 pool connections, and busy_timeout_ms 1..=30000".into(),
        ));
    }
    Ok(())
}

fn validate_shutdown(config: &AppConfig) -> Result<(), ConfigError> {
    if !(1_000..=60_000).contains(&config.shutdown.grace_ms) {
        return Err(ConfigError::Validation(
            "shutdown.grace_ms must be 1000..=60000".into(),
        ));
    }
    Ok(())
}

fn validate_provider_health(
    config: &crate::config::ProviderHealthConfig,
) -> Result<(), ConfigError> {
    let used = config.used_interval();
    let stale = config.stale_after();
    let usage = config.usage_window();
    let valid = used.is_some_and(|value| (30..=3_600).contains(&value.as_secs()))
        && stale.is_some_and(|value| (60..=86_400).contains(&value.as_secs()))
        && usage.is_some_and(|value| (3_600..=31_536_000).contains(&value.as_secs()))
        && used.zip(stale).is_some_and(|(used, stale)| stale >= used);
    if !valid {
        return Err(ConfigError::Validation(
            "provider_health durations must be valid (used_interval 30s..=1h, stale_after 1m..=24h and not shorter than used_interval, usage_window 1h..=365d)".into(),
        ));
    }
    Ok(())
}

fn validate_transport(config: &AppConfig) -> Result<(), ConfigError> {
    if !matches!(config.server.public_ws_url.scheme(), "ws" | "wss") {
        return Err(ConfigError::Validation(
            "server.public_ws_url must use ws or wss".into(),
        ));
    }
    if let Some(origin) = config.server.trusted_origins.iter().find(|url| {
        !matches!(url.scheme(), "http" | "https")
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
    }) {
        return Err(ConfigError::Validation(format!(
            "server.trusted_origins entry {origin} must be an http(s) origin without a path"
        )));
    }
    if config.server.hello_timeout_ms == 0
        || !(4_000..=1_048_576).contains(&config.websocket.max_frame_bytes)
    {
        return Err(ConfigError::Validation(
            "hello timeout and WebSocket maximum frame size must be valid".into(),
        ));
    }
    let ws = &config.websocket;
    // Opt-in Pings only help keep a connection alive when they fall inside the idle window.
    if ws.write_timeout_ms == 0
        || (ws.idle_timeout_ms > 0
            && ws.ping_interval_ms > 0
            && ws.ping_interval_ms >= ws.idle_timeout_ms)
    {
        return Err(ConfigError::Validation(
            "websocket.write_timeout_ms must be positive and websocket.ping_interval_ms, when \
             set, must be shorter than websocket.idle_timeout_ms"
                .into(),
        ));
    }
    Ok(())
}

fn validate_audio(config: &AppConfig) -> Result<(), ConfigError> {
    let audio = &config.audio;
    if !(1_000..=120_000).contains(&audio.max_utterance_ms)
        || !audio
            .max_utterance_ms
            .is_multiple_of(crate::config::AUDIO_FRAME_MS)
    {
        return Err(ConfigError::Validation(
            "audio.max_utterance_ms must be 1000..=120000 and divisible by the 60 ms frame".into(),
        ));
    }
    Ok(())
}

fn validate_capacity(config: &AppConfig) -> Result<(), ConfigError> {
    if [
        config.limits.session_event_queue,
        config.limits.outbound_control_queue,
        config.limits.urgent_control_queue,
        config.limits.outbound_audio_queue,
        config.limits.max_active_turns,
        config.limits.llm_concurrency,
        config.limits.tts_concurrency,
    ]
    .contains(&0)
    {
        return Err(ConfigError::Validation(
            "queue and delivery capacities must be positive".into(),
        ));
    }
    if config.llm.max_history_messages == 0 || config.llm.max_tool_result_chars == 0 {
        return Err(ConfigError::Validation(
            "LLM history and tool result limits must be positive".into(),
        ));
    }
    validate_tool_rounds(&config.llm.tools)?;
    if config.mcp.call_timeout_ms == 0 || config.mcp.discovery_timeout_ms == 0 {
        return Err(ConfigError::Validation("MCP timeouts must be valid".into()));
    }
    let mut policy_names = std::collections::HashSet::new();
    if config
        .mcp
        .tool_policy
        .iter()
        .any(|policy| policy.name.trim().is_empty() || !policy_names.insert(&policy.name))
    {
        return Err(ConfigError::Validation(
            "MCP tool policy names must be unique and non-empty".into(),
        ));
    }
    let network = &config.mcp.external.network;
    if network.allowed_hosts.iter().any(|host| {
        host.is_empty()
            || host.len() > 253
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'*'))
    }) {
        return Err(ConfigError::Validation(
            "External MCP network allowlist must contain valid host patterns".into(),
        ));
    }
    validate_external_mcp(&config.mcp.external)
}

/// The Tool-round Executor's caps are the last thing an operator can widen, so each one is bounded
/// by a fixed hard ceiling here rather than trusted downstream.
///
/// A `0` is refused alongside an out-of-range value on purpose: these are policy caps, and a cap of
/// zero would mean the executor silently refuses every tool call rather than the deployment
/// failing loudly at startup.
pub(super) fn validate_tool_rounds(
    tools: &crate::config::LlmToolsConfig,
) -> Result<(), ConfigError> {
    if !(1..=32).contains(&tools.max_calls_per_round) {
        return Err(ConfigError::Validation(
            "Tool calls per round must be between 1 and 32".into(),
        ));
    }
    if !(1..=8).contains(&tools.max_rounds_per_turn) {
        return Err(ConfigError::Validation(
            "Tool rounds per turn must be between 1 and 8".into(),
        ));
    }
    if !(1..=120_000).contains(&tools.execution_budget_ms) {
        return Err(ConfigError::Validation(
            "Tool execution budget must be between 1 and 120000 milliseconds".into(),
        ));
    }
    Ok(())
}

/// External MCP budgets and caps are deployment policy, so every bound is checked once here,
/// before a listener binds, and never re-derived by the admission path.
fn validate_external_mcp(external: &crate::config::ExternalMcpConfig) -> Result<(), ConfigError> {
    let limits = &external.limits;
    if external.per_server_resolution_timeout_ms == 0
        || external.overall_resolution_budget_ms == 0
        || external.overall_resolution_budget_ms < external.per_server_resolution_timeout_ms
    {
        return Err(ConfigError::Validation(
            "External MCP resolution timeouts must be positive and the overall budget must not be smaller than one server timeout"
                .into(),
        ));
    }
    if !(1..=64).contains(&external.max_concurrent_calls_per_server) {
        return Err(ConfigError::Validation(
            "External MCP per-server call concurrency must be between 1 and 64".into(),
        ));
    }
    // Operator values are capped by fixed hard ceilings so persistent configuration can never
    // describe an unbounded catalog or an unbounded response body.
    if limits.max_tools_per_server == 0
        || limits.max_tools_per_server > 512
        || limits.max_tools_per_session == 0
        || limits.max_tools_per_session > 2_048
        || limits.max_tool_schema_bytes == 0
        || limits.max_tool_schema_bytes > 65_536
        || limits.max_tool_description_bytes == 0
        || limits.max_tool_description_bytes > 16_384
        || limits.max_external_tool_result_bytes == 0
        || limits.max_external_tool_result_bytes > 65_536
        || limits.max_pages_per_server == 0
        || limits.max_pages_per_server > 256
    {
        return Err(ConfigError::Validation(
            "External MCP catalog limits must be positive and within their hard ceilings".into(),
        ));
    }
    // A catalog that legally cannot be buffered in one response is refused here rather than
    // becoming a server that silently fails to resolve at admission.
    if crate::tools::external_mcp::response_byte_cap(limits).is_none() {
        return Err(ConfigError::Validation(
            "External MCP catalog limits describe a page larger than one response can hold; lower max_tools_per_server or max_tool_schema_bytes".into(),
        ));
    }
    Ok(())
}

fn validate_workers(config: &AppConfig) -> Result<(), ConfigError> {
    crate::providers::capacity::CapacityPlan::new(config)
        .validate()
        .map_err(|error| ConfigError::Validation(error.to_string()))
}

/// Checks `[runtime]`, the settings the server owns for every provider of an adapter.
fn validate_runtime(config: &AppConfig) -> Result<(), ConfigError> {
    if config
        .runtime
        .onnx
        .threads
        .iter()
        .any(|(adapter, threads)| {
            crate::providers::local_model_identity(adapter).is_none()
                || !(1..=128).contains(threads)
        })
        || config.runtime.chillaudio.ws_url.scheme() != "wss"
        || config.runtime.chillaudio.ws_url.host_str().is_none()
        || !(1..=120_000).contains(&config.runtime.chillaudio.timeout_ms)
        || config.runtime.edge_tts.ws_url.scheme() != "wss"
        || config.runtime.edge_tts.ws_url.host_str().is_none()
        || config
            .runtime
            .edge_tts
            .trusted_client_token
            .trim()
            .is_empty()
        || config.runtime.edge_tts.sec_ms_gec_version.trim().is_empty()
        || !(1..=120_000).contains(&config.runtime.edge_tts.timeout_ms)
    {
        return Err(ConfigError::Validation(
            "invalid server-owned provider runtime configuration".into(),
        ));
    }
    Ok(())
}

fn validate_providers(config: &AppConfig, declared: &DeclaredProviders) -> Result<(), ConfigError> {
    use crate::config::{LlmInstanceConfig, TtsInstanceConfig};
    let registry = crate::providers::compiled_provider_adapter_registry();
    for (id, instance) in &declared.providers.vad.instances {
        validate_instance_id(id)?;
        registry.vad_factory(instance.adapter()).map_err(|_| {
            ConfigError::Validation(format!(
                "VAD instance `{id}` uses adapter `{}` which is not compiled into this binary",
                instance.adapter()
            ))
        })?;
        if let crate::config::VadInstanceConfig::SileroOnnx(vad) = instance
            && (vad.min_speech_ms == 0
                || vad.end_silence_ms == 0
                || vad.pre_roll_ms > config.audio.max_utterance_ms
                || vad.num_threads <= 0
                || !vad.speech_threshold.is_finite()
                || !vad.exit_threshold.is_finite()
                || !(0.0..=1.0).contains(&vad.exit_threshold)
                || vad.exit_threshold >= vad.speech_threshold
                || vad.speech_threshold > 1.0
                || vad.model.trim().is_empty())
        {
            return Err(ConfigError::Validation(format!(
                "VAD instance `{id}` has invalid thresholds, durations, or model identity"
            )));
        }
    }
    for (id, instance) in &declared.providers.asr.instances {
        validate_instance_id(id)?;
        registry.asr_factory(instance.adapter()).map_err(|_| {
            ConfigError::Validation(format!(
                "ASR instance `{id}` uses adapter `{}` which is not compiled into this binary",
                instance.adapter()
            ))
        })?;
        match instance {
            crate::config::AsrInstanceConfig::ZipformerSherpa(asr)
                if asr.num_threads <= 0 || asr.model.trim().is_empty() =>
            {
                return Err(ConfigError::Validation(format!(
                    "ASR instance `{id}` has invalid runtime options or model identity"
                )));
            }
            crate::config::AsrInstanceConfig::GipformerSherpaOffline(asr)
                if asr.model.trim().is_empty()
                    || asr.num_threads <= 0
                    || !matches!(
                        asr.decoding_method.as_str(),
                        "greedy_search" | "modified_beam_search"
                    )
                    || asr.max_active_paths <= 0 =>
            {
                return Err(ConfigError::Validation(format!(
                    "Gipformer ASR instance `{id}` has invalid model identity or runtime options"
                )));
            }
            crate::config::AsrInstanceConfig::SenseVoiceSherpaOffline(asr)
                if asr.model.trim().is_empty()
                    || asr.num_threads <= 0
                    || !crate::providers::asr::sensevoice::config::valid_language(
                        &asr.language,
                    ) =>
            {
                return Err(ConfigError::Validation(format!(
                    "SenseVoice ASR instance `{id}` has invalid model identity, language, or runtime options"
                )));
            }
            crate::config::AsrInstanceConfig::ChillAudioTaskAsr(asr) if !asr.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "ChillAudio Task ASR instance `{id}` has an unsupported language"
                )));
            }
            #[cfg(feature = "qualification-providers")]
            crate::config::AsrInstanceConfig::QualificationAsr(_) => {}
            _ => {}
        }
    }
    for (id, instance) in &declared.providers.llm.instances {
        validate_instance_id(id)?;
        registry.llm_factory(instance.adapter()).map_err(|_| {
            ConfigError::Validation(format!(
                "LLM instance `{id}` uses adapter `{}` which is not compiled into this binary",
                instance.adapter()
            ))
        })?;
        match instance {
            LlmInstanceConfig::Openai(openai) => {
                let http_allowed = openai.base_url.scheme() == "http"
                    && match openai.base_url.host_str() {
                        Some("localhost") => true,
                        Some(host) => host.parse::<IpAddr>().is_ok_and(|ip| match ip {
                            IpAddr::V4(ip) => {
                                ip.is_private() || ip.is_link_local() || ip.is_loopback()
                            }
                            IpAddr::V6(ip) => {
                                ip.is_unique_local()
                                    || ip.is_unicast_link_local()
                                    || ip.is_loopback()
                            }
                        }),
                        None => false,
                    };
                let scheme_allowed = openai.base_url.scheme() == "https" || http_allowed;
                if !scheme_allowed
                    || openai.base_url.host_str().is_none()
                    || openai.model.trim().is_empty()
                    || openai.timeout_ms == 0
                {
                    return Err(ConfigError::Validation(format!(
                        "LLM instance `{id}` has invalid OpenAI URL, model, or timeout"
                    )));
                }
            }
            LlmInstanceConfig::OpenCodeFree(options) if !options.valid() => {
                return Err(ConfigError::Validation(format!(
                    "LLM instance `{id}` has invalid OpenCode Free model or timeout"
                )));
            }
            LlmInstanceConfig::OpenCodeFree(_) => {}
            #[cfg(feature = "qualification-providers")]
            LlmInstanceConfig::QualificationLlm(_) => {}
        }
    }
    for (id, instance) in &declared.providers.tts.instances {
        validate_instance_id(id)?;
        registry.tts_factory(instance.adapter()).map_err(|_| {
            ConfigError::Validation(format!(
                "TTS instance `{id}` uses adapter `{}` which is not compiled into this binary",
                instance.adapter()
            ))
        })?;
        match instance {
            TtsInstanceConfig::ZeroTtsOnnx(tts)
                if tts.model.trim().is_empty()
                    || tts.voice.trim().is_empty()
                    || tts.num_threads <= 0 =>
            {
                return Err(ConfigError::Validation(format!(
                    "ZeroTTS instance `{id}` has invalid model, voice, or thread count"
                )));
            }
            TtsInstanceConfig::Vieneu(tts) if !tts.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "Native VieNeu instance `{id}` has invalid voice, language, model, threads, or speed (Nano: 50-200%, Turbo: 100%)"
                )));
            }
            TtsInstanceConfig::ChillAudioWs(tts)
                if tts.ws_url.scheme() != "wss"
                    || tts.ws_url.host_str().is_none()
                    || tts.app_key.expose().trim().is_empty()
                    || tts.token.expose().trim().is_empty()
                    || tts.voice.trim().is_empty()
                    || tts.timeout_ms == 0 =>
            {
                return Err(ConfigError::Validation(format!(
                    "ChillAudio instance `{id}` has invalid URL, credential, voice, or timeout"
                )));
            }
            TtsInstanceConfig::EdgeTts(tts)
                if tts.ws_url.scheme() != "wss"
                    || tts.ws_url.host_str().is_none()
                    || tts.trusted_client_token.trim().is_empty()
                    || tts.sec_ms_gec_version.trim().is_empty()
                    || !(1..=120_000).contains(&tts.timeout_ms)
                    || !tts.valid_selection() =>
            {
                return Err(ConfigError::Validation(format!(
                    "Edge TTS instance `{id}` has invalid URL, token, voice, language, rate, pitch, or timeout"
                )));
            }
            TtsInstanceConfig::KokoroViOnnx(tts)
                if tts.model.trim().is_empty()
                    || tts.voice.trim().is_empty()
                    || tts.language != "vi-VN"
                    || tts.num_threads <= 0
                    || !(50..=200).contains(&tts.speed_percent) =>
            {
                return Err(ConfigError::Validation(format!(
                    "Kokoro Vietnamese instance `{id}` has invalid model, voice, language, threads, or speed"
                )));
            }
            TtsInstanceConfig::ChillAudioTaskTts(tts) if !tts.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "ChillAudio Task TTS instance `{id}` has an unknown voice or a language that does not match it"
                )));
            }
            TtsInstanceConfig::KokoroViLiteOnnx(tts) if !tts.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "Kokoro Vietnamese Lite instance `{id}` has invalid model, voice, language, threads, or speed"
                )));
            }
            TtsInstanceConfig::VifastttsOnnx(tts) if !tts.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "ViFastTts instance `{id}` has invalid model, voice, language, threads, or speed"
                )));
            }
            TtsInstanceConfig::BambuOnnx(tts) if !tts.valid_selection() => {
                return Err(ConfigError::Validation(format!(
                    "Bambu Breeze instance `{id}` has invalid model, voice, language, threads, or speed"
                )));
            }
            #[cfg(feature = "qualification-providers")]
            TtsInstanceConfig::QualificationTts(_) => {}
            _ => {}
        }
    }
    let defaults = &declared.provider_defaults;
    require_instance(
        "default VAD",
        &defaults.vad,
        &declared.providers.vad.instances,
    )?;
    require_instance(
        "default ASR",
        &defaults.asr,
        &declared.providers.asr.instances,
    )?;
    require_instance(
        "default LLM",
        &defaults.llm,
        &declared.providers.llm.instances,
    )?;
    require_instance(
        "default TTS",
        &defaults.tts,
        &declared.providers.tts.instances,
    )?;
    Ok(())
}

fn validate_vision(config: &AppConfig) -> Result<(), ConfigError> {
    const HARD_MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
    let vision = &config.vision;
    if vision.max_image_bytes == 0
        || vision.max_image_bytes > HARD_MAX_IMAGE_BYTES
        || vision.max_question_bytes == 0
    {
        return Err(ConfigError::Validation(
            "Vision image and question limits must be within supported bounds".into(),
        ));
    }
    if !vision.enabled {
        return Ok(());
    }
    if vision.advertise_via_mcp {
        let public_url = vision.public_url.as_ref().ok_or_else(|| {
            ConfigError::Validation("vision.advertise_via_mcp requires vision.public_url".into())
        })?;
        if public_url.path() != "/mcp/vision/explain" || public_url.query().is_some() {
            return Err(ConfigError::Validation(
                "vision.public_url must be the Vision endpoint and must not contain query parameters".into(),
            ));
        }
        if config.auth.token.is_empty() {
            return Err(ConfigError::Validation(
                "vision.advertise_via_mcp requires auth.token".into(),
            ));
        }
    }
    Ok(())
}

fn validate_instance_id(id: &str) -> Result<(), ConfigError> {
    if id.is_empty()
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
    {
        return Err(ConfigError::Validation(format!(
            "provider instance id `{id}` is invalid"
        )));
    }
    Ok(())
}

fn require_instance<T>(
    kind: &str,
    id: &str,
    instances: &std::collections::BTreeMap<String, T>,
) -> Result<(), ConfigError> {
    // An empty key sets no file default; the Admin web chooses it instead (ADR 0171).
    if id.is_empty() || instances.contains_key(id) {
        Ok(())
    } else {
        Err(ConfigError::Validation(format!(
            "agent {kind} provider `{id}` does not exist"
        )))
    }
}

fn validate_speech_output(config: &AppConfig) -> Result<(), ConfigError> {
    let output = &config.speech_output;
    if config.tts.timeout_ms == 0
        || output.min_chars == 0
        || output.min_chars > output.soft_break_min_chars
        || output.soft_break_min_chars > output.max_chars
        || output.pending_segments == 0
        || output.pending_segments > 64
    {
        return Err(ConfigError::Validation(
            "SpeechOutput bounds and TTS timeout must be valid".into(),
        ));
    }
    Ok(())
}

fn validate_deployment(config: &AppConfig) -> Result<(), ConfigError> {
    if config.runtime.onnx.library.as_os_str().is_empty() {
        return Err(ConfigError::Validation(
            "runtime.onnx.library must be set".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;

/// Providers and their defaults live in the database (ADR 0171). A server config that still
/// declares them is refused, so nothing in the file is silently ignored.
fn reject_file_providers(text: &str) -> Result<(), ConfigError> {
    let root = toml::from_str::<toml::Table>(text).unwrap_or_default();
    for section in ["providers", "provider_defaults"] {
        if root.contains_key(section) {
            return Err(ConfigError::Validation(format!(
                "[{section}] was removed from the server config: providers and their defaults are managed on the Admin web; delete the section"
            )));
        }
    }
    Ok(())
}

impl DeclaredProviders {
    fn apply_env_secrets(&mut self) {
        for (id, instance) in &mut self.providers.llm.instances {
            if let crate::config::LlmInstanceConfig::Openai(openai) = instance {
                apply_provider_env_secret(id, "openai", &mut openai.api_key);
            }
        }
        for (id, instance) in &mut self.providers.tts.instances {
            instance.apply_provider_env_secret(id);
        }
    }
}
