use crate::services::provider_diagnostic::ProviderDiagnosticFailureCause;
use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use tokio::net::TcpListener;
use url::Url;

use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher},
    providers::llm::{LlmError, LlmEvent, LlmOperation, LlmProvider, LlmRequest},
    services::llm_gateway::{
        FakeOAuthVendorDriver, GatewayBinding, GatewayVendor, ImportCookieAccountRequest,
        LlmGatewayHub, OAuthCallbackSubmission, OAuthVendorDriver, StartOAuthLoginRequest,
    },
};

use super::{
    GatewayHttpProvider, GatewayProvider, LlmGatewayConfig, LlmGatewayProvider, MuseProvider,
    muse::tests::{FakeMuseVmTransport, FakeStreamTurn, FakeVmAccount, SINGLE_COOKIE},
};

#[test]
fn llm_gateway_descriptor_hides_legacy_browser_fields() {
    let fields = super::descriptor::DESCRIPTOR.config_schema.fields;
    assert!(
        fields
            .iter()
            .all(|field| { field.key != "cdp_port" && field.key != "headless" })
    );
}

async fn create_test_hub() -> Arc<LlmGatewayHub> {
    let db = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("sqlite memory");
    let cipher = Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let mut drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    for vendor in GatewayVendor::ALL {
        drivers.insert(vendor, Arc::new(FakeOAuthVendorDriver::new(vendor)));
    }
    Arc::new(LlmGatewayHub::with_drivers(
        Some(db.pool().clone()),
        cipher,
        drivers,
    ))
}

#[tokio::test]
async fn llm_gateway_openai_llm_stream_usage_is_reported_once_and_missing_usage_stays_unknown() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let db = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("sqlite memory");
    let cipher = Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let mut drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    let mut copilot_fake = None;
    for vendor in GatewayVendor::ALL {
        let driver = Arc::new(FakeOAuthVendorDriver::new(vendor));
        if vendor == GatewayVendor::GithubCopilot {
            copilot_fake = Some(Arc::clone(&driver));
        }
        drivers.insert(vendor, driver);
    }
    let copilot_fake = copilot_fake.expect("copilot fake driver");
    copilot_fake.set_device_ready(true);
    let hub = Arc::new(LlmGatewayHub::with_drivers(
        Some(db.pool().clone()),
        cipher,
        drivers,
    ));
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::GithubCopilot,
            label: "Copilot usage fixture".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Copilot device login");
    hub.poll_oauth_login(&challenge.session_id)
        .await
        .expect("complete Copilot device login");

    let calls = Arc::new(AtomicUsize::new(0));
    let route_calls = Arc::clone(&calls);
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(move |State(calls): State<Arc<AtomicUsize>>, body: axum::body::Bytes| async move {
                let request: serde_json::Value = serde_json::from_slice(&body).expect("request JSON");
                assert_eq!(request["stream_options"]["include_usage"], true);
                let call = calls.fetch_add(1, Ordering::SeqCst);
                let sse = if call == 0 {
                    concat!(
                        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":24,\"completion_tokens\":6,\"prompt_tokens_details\":{\"cached_tokens\":8},\"completion_tokens_details\":{\"reasoning_tokens\":2}}}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                (StatusCode::OK, [("content-type", "text/event-stream")], sse)
            }),
        )
        .with_state(route_calls);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let config = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::GithubCopilot),
        model: "gpt-4o".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(256),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&config, Arc::clone(&hub)).expect("provider");

    let mut measured = provider
        .stream(LlmRequest::text_turn("measured request".to_owned()))
        .await
        .expect("open measured stream");
    let mut usages = Vec::new();
    while let Some(event) = measured.next().await {
        match event.expect("measured stream event") {
            LlmEvent::Usage(usage) => usages.push(usage),
            LlmEvent::Finished => break,
            _ => {}
        }
    }
    assert_eq!(usages.len(), 1);
    assert_eq!(usages[0].input_tokens, 24);
    assert_eq!(usages[0].output_tokens, 6);
    assert_eq!(usages[0].cached_input_tokens, Some(8));
    assert_eq!(usages[0].reasoning_tokens, Some(2));

    let mut unknown = provider
        .stream(LlmRequest::text_turn("unknown request".to_owned()))
        .await
        .expect("open stream without usage");
    let mut unknown_usage_count = 0;
    while let Some(event) = unknown.next().await {
        if matches!(event.expect("unknown stream event"), LlmEvent::Usage(_)) {
            unknown_usage_count += 1;
        }
    }
    assert_eq!(unknown_usage_count, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn llm_gateway_provider_streams_anthropic_and_rotates_on_429_without_retry() {
    let hub = create_test_hub().await;

    let ch1 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude #1".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch1");
    let acc1 = hub
        .complete_oauth_login(
            &ch1.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "code_1".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        crate::services::llm_gateway::UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("set acc1 priority 10 so it is deterministically first in pool");

    let ch2 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude #2".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch2");
    let _acc2 = hub
        .complete_oauth_login(
            &ch2.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "code_2".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc2");

    let rate_limit_token = "Bearer tok_anthropic_code_1".to_string();
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(rl_tok): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let beta = headers
                        .get("anthropic-beta")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(beta, "oauth-2025-04-20");

                    if auth == rl_tok {
                        return (
                            StatusCode::TOO_MANY_REQUESTS,
                            [("retry-after", "60")],
                            "rate limited",
                        )
                            .into_response();
                    }
                    let sse = concat!(
                        "event: message_start\n",
                        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":31,\"cache_read_input_tokens\":12}}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Xin chào \"}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"từ Claude!\"}}\n\n",
                        "event: message_delta\n",
                        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n",
                        "event: message_stop\n",
                        "data: {\"type\":\"message_stop\"}\n\n"
                    );
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(rate_limit_token);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&cfg, Arc::clone(&hub)).expect("provider");

    // Call #1 hits acc1 -> 429 Too Many Requests -> marks acc1 in Cooldown AND automatically retries on acc2 within the same call
    let mut stream = provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("first call automatically fails over from acc1 (429) to acc2");
    let mut collected = String::new();
    let mut usage_events = Vec::new();
    let mut finished = false;
    while let Some(ev) = stream.next().await {
        match ev.expect("event") {
            LlmEvent::TextDelta(delta) => collected.push_str(&delta),
            LlmEvent::Usage(usage) => usage_events.push(usage),
            LlmEvent::Finished => {
                finished = true;
                break;
            }
            _ => {}
        }
    }
    assert_eq!(collected, "Xin chào từ Claude!");
    assert!(finished, "usage must precede Finished");
    assert_eq!(usage_events.len(), 1);
    assert_eq!(usage_events[0].input_tokens, 31);
    assert_eq!(usage_events[0].output_tokens, 7);
    assert_eq!(usage_events[0].cached_input_tokens, Some(12));
    assert_eq!(usage_events[0].reasoning_tokens, None);

    let views = hub
        .list_accounts(Some(GatewayVendor::Anthropic))
        .await
        .expect("list");
    let view1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .expect("view1");
    assert!(view1.cooldown_remaining_secs > 0);
}

#[tokio::test]
async fn openai_adapter_with_gateway_binding_delegates_to_llm_gateway_provider_and_validates_raw() {
    let validated_gw = crate::database::providers::config::validate_raw(
        "llm_gateway",
        r#"{"gateway_binding":"pool:openai_codex","model":"gpt-5.3-codex"}"#,
    )
    .expect("llm_gateway config should validate");
    assert!(validated_gw.contains("pool:openai_codex"));

    let validated_openai = crate::database::providers::config::validate_raw(
        "openai",
        r#"{"model":"gpt-5.3-codex","gateway_binding":"pool:openai_codex"}"#,
    )
    .expect("openai config with gateway_binding should validate without api_key or base_url");
    assert!(validated_openai.contains("gateway_binding"));

    let openai_cfg = crate::config::OpenAiConfig {
        base_url: Url::parse("https://api.openai.com/v1").expect("url"),
        api_key: crate::config::SecretString::default(),
        gateway_binding: Some(GatewayBinding::Pool(GatewayVendor::OpenaiCodex)),
        model: "gpt-5.3-codex".to_owned(),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
    };
    let instance = crate::config::LlmInstanceConfig::Openai(openai_cfg);
    let factory = crate::providers::compiled_provider_adapter_registry()
        .llm_factory("openai")
        .expect("openai factory");
    let provider = factory
        .build(
            &instance,
            &crate::providers::ProviderBuildContext::isolated(),
        )
        .expect("openai factory delegates to LlmGatewayProvider when gateway_binding is set");
    assert_eq!(provider.adapter(), "openai");

    // Verify `provider_secret_env_for_config` suppresses env fallback for gateway-bound openai rows
    assert!(
        crate::database::secrets::provider_secret_env_for_config(
            "llm_gw_openai",
            "openai",
            &validated_openai
        )
        .is_none()
    );
    assert_eq!(
        crate::database::secrets::provider_secret_env_for_config(
            "llm_plain_openai",
            "openai",
            r#"{"base_url":"https://api.openai.com/v1","model":"gpt-4o"}"#
        )
        .as_deref(),
        Some("VOICE_PROVIDER_LLM_PLAIN_OPENAI_API_KEY")
    );
}

#[tokio::test]
async fn llm_gateway_provider_diagnostic_and_orchestrator_custom_executor() {
    use std::collections::HashMap;
    use tokio_util::sync::CancellationToken;

    use crate::{
        app::AppState,
        config::AppConfig,
        database::DesiredProvider,
        lifecycle::RuntimeLifecycle,
        providers::LoadedProviders,
        services::{
            provider_runtime::{FactoryMaterializer, ProviderRuntimeManager, RuntimeLimits},
            provider_test::{
                ProviderTestDraft, ProviderTestInput, ProviderTestOutput, ProviderTestRunner,
            },
            task_flow::ResolvedLlmProvider,
        },
    };
    use orchestrator::{
        ModelGateway, ModelMessage, ModelParams, ModelRequest, ModelRole, ModelTool, RequestLimits,
        StreamEvent,
    };

    let hub = create_test_hub().await;

    // 1. Login OpenaiCodex account (FakeOAuthVendorDriver attaches `ChatGPT-Account-Id: acct_fake_codex`)
    let ch_codex = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Codex Team #1".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start codex");
    hub.complete_oauth_login(
        &ch_codex.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "codex_code_1".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete codex");

    // 2. Login Anthropic account (FakeOAuthVendorDriver attaches `anthropic-beta: oauth-2025-04-20`)
    let ch_claude = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude Team #1".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start claude");
    hub.complete_oauth_login(
        &ch_claude.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "claude_code_1".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete claude");

    // Mirror bootstrap: the hub reloads its SQLite snapshot before provider materialization.
    hub.reload_snapshot()
        .await
        .expect("reload gateway accounts");

    let app = Router::new()
        .route(
            "/backend-api/codex/responses",
            post(|headers: HeaderMap, body: axum::body::Bytes| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(auth, "Bearer tok_openai_codex_codex_code_1");
                let acct_id = headers
                    .get("chatgpt-account-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(acct_id, "acct_codex_test");
                let originator = headers
                    .get("originator")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(originator, "codex_cli_rs");

                let payload: serde_json::Value =
                    serde_json::from_slice(&body).expect("codex responses json body");
                assert_eq!(payload.get("store").and_then(|v| v.as_bool()), Some(false));
                assert_eq!(payload.get("stream").and_then(|v| v.as_bool()), Some(true));
                assert!(
                    payload
                        .get("instructions")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| !s.trim().is_empty()),
                    "Codex Responses API requires non-empty instructions"
                );
                assert!(
                    payload.get("input").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty()),
                    "Codex Responses API requires non-empty input array"
                );
                assert!(
                    payload.get("max_tokens").is_none()
                        && payload.get("max_output_tokens").is_none()
                        && payload.get("temperature").is_none(),
                    "Codex Responses API rejects max_tokens / max_output_tokens / temperature"
                );

                // Simulate ChatGPT Codex rejecting retired `gpt-5-codex` model so fallback to `gpt-5.6-terra` is verified
                let model = payload.get("model").and_then(|v| v.as_str()).unwrap_or("");
                if model == "gpt-5-codex" {
                    return (
                        StatusCode::BAD_REQUEST,
                        [("content-type", "application/json")],
                        r#"{"detail":"The 'gpt-5-codex' model is not supported when using Codex with a ChatGPT account.","error":{"type":"invalid_request_error","code":"model_not_found","message":"The 'gpt-5-codex' model is not supported when using Codex with a ChatGPT account."}}"#,
                    )
                        .into_response();
                }
                assert_eq!(model, "gpt-5.6-terra");

                let sse = concat!(
                    "event: response.created\n",
                    "data: {\"type\":\"response.created\",\"sequence_number\":0}\n\n",
                    "event: response.output_text.delta\n",
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Codex diagnostic \"}\n\n",
                    "event: response.output_text.delta\n",
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"& orchestrator OK\"}\n\n",
                    "event: response.completed\n",
                    "data: {\"type\":\"response.completed\",\"sequence_number\":3,\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":45,\"output_tokens\":9,\"input_tokens_details\":{\"cached_tokens\":18},\"output_tokens_details\":{\"reasoning_tokens\":4}}}}\n\n"
                );
                (
                    StatusCode::OK,
                    [("content-type", "text/event-stream")],
                    sse,
                )
                    .into_response()
            }),
        )
        .route(
            "/v1/messages",
            post(|headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(auth, "Bearer tok_anthropic_claude_code_1");
                let beta = headers
                    .get("anthropic-beta")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(beta, "oauth-2025-04-20");

                let sse = concat!(
                    "event: content_block_delta\n",
                    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Đang tra cứu Wiki...\"}}\n\n",
                    "event: content_block_start\n",
                    "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_01\",\"name\":\"wiki_search\",\"input\":{}}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"Rust\\\"}\"}}\n\n",
                    "event: content_block_stop\n",
                    "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                    "event: message_stop\n",
                    "data: {\"type\":\"message_stop\"}\n\n"
                );
                (
                    StatusCode::OK,
                    [("content-type", "text/event-stream")],
                    sse,
                )
                    .into_response()
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let codex_base_url = format!("http://{addr}/backend-api/codex");
    let claude_base_url = format!("http://{addr}/v1");

    // 3. Verify `ProviderTestRunner::run` with `adapter = "llm_gateway"` and `gateway_binding = "pool:openai_codex"`
    let cfg_path =
        std::env::temp_dir().join(format!("llm-gw-draft-test-{}.toml", uuid::Uuid::new_v4()));
    std::fs::write(
        &cfg_path,
        format!(
            r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[database]
url = "sqlite://{}"
[api]
enabled = true
jwt_secret = "gw-draft-test-jwt-signing-secret-0123456789"
"#,
            cfg_path.with_extension("db").display()
        ),
    )
    .expect("write test config");
    let app_config = AppConfig::parse_and_resolve(&cfg_path).expect("parse config");
    let _ = std::fs::remove_file(&cfg_path);
    let cipher: Arc<dyn crate::database::secrets::SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let lifecycle = RuntimeLifecycle::new(std::time::Duration::from_millis(1_000));
    let mut state = AppState::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        app_config.clone(),
        LoadedProviders::default(),
        None,
        None,
        Arc::clone(&cipher),
        lifecycle.clone(),
        crate::app::GatewayRuntimeDependencies {
            usage_ledger: None,
            hub: Arc::clone(&hub),
        },
    );
    let builder = FactoryMaterializer::new_with_context(
        Arc::new(app_config),
        Arc::clone(&cipher),
        HashMap::from([("llm_gateway".into(), 1), ("openai".into(), 1)]),
        state.worker_supervisor.clone(),
        (*state.provider_build_context).clone(),
    )
    .expect("factory materializer");
    let manager = ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 2,
            max_waiters: 8,
            max_resident_bytes: Some(1024 * 1024),
            max_resources: 8,
            max_version_entries: 16,
            admission_timeout_ms: 5_000,
            failure_cooldown_ms: 1,
            idle_ttl_ms: 1,
        },
        Arc::new(builder),
        lifecycle.gate().clone(),
        Arc::new(crate::services::provider::runtime::FixedMemoryProbe::large()),
    )
    .expect("runtime manager");
    state = state.with_runtime_manager(manager);

    let runner = ProviderTestRunner {
        diagnostics: &state.provider_diagnostics,
        database: None,
        secrets: Arc::clone(&cipher),
    };
    let draft = ProviderTestDraft {
        kind: "llm".to_owned(),
        adapter: "llm_gateway".to_owned(),
        config_json: serde_json::json!({
            "gateway_binding": "pool:openai_codex",
            "model": "gpt-5-codex",
            "base_url": codex_base_url,
        }),
        api_key: None,
        saved_credential: None,
    };
    let diag_out = runner
        .run(draft, ProviderTestInput::Llm("ping".to_owned()))
        .await
        .expect("ProviderTestRunner::run on llm_gateway should succeed");
    match diag_out {
        ProviderTestOutput::Text { text, .. } => {
            assert_eq!(text, "Codex diagnostic & orchestrator OK");
        }
        _ => panic!("expected text output from LLM diagnostic"),
    }

    // Also verify `DesiredProvider` materialization with `adapter = "llm_gateway"` via `ProviderRuntimeManager`
    let desired = DesiredProvider {
        id: 1,
        key: "gw_codex_db".to_owned(),
        kind: "llm".to_owned(),
        adapter: "llm_gateway".to_owned(),
        config_json: serde_json::json!({
            "gateway_binding": "pool:openai_codex",
            "model": "gpt-5-codex",
            "base_url": codex_base_url,
        })
        .to_string(),
        secret_ref: None,
        revision: 1,
    };
    let rt_manager = state
        .provider_runtime_manager
        .as_ref()
        .expect("runtime manager");
    let lease = rt_manager
        .acquire_until(desired, rt_manager.admission_deadline())
        .await
        .expect("DesiredProvider with adapter=llm_gateway should materialize");
    assert_eq!(
        lease
            .runtimes()
            .expect("runtimes")
            .llm
            .get("gw_codex_db")
            .expect("llm instance")
            .provider()
            .adapter(),
        "llm_gateway"
    );

    // 4. Verify `ServerModelGateway` routes `llm_gateway` providers
    // for both OpenAI Codex and Anthropic, preserving `extra_headers` and tool calls
    let resolved_codex = ResolvedLlmProvider {
        provider_ref: "gw_codex".to_owned(),
        name: "Codex Pool".to_owned(),
        source: "database",
        adapter: "llm_gateway".to_owned(),
        model: "gpt-5-codex".to_owned(),
        base_url: codex_base_url.clone(),
        api_key: None,
        gateway_binding: Some(GatewayBinding::Pool(GatewayVendor::OpenaiCodex)),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 1024,
        context_limit_tokens: 128_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".to_owned()],
        muse_options: None,
    };
    let usage_db = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("usage ledger sqlite");
    let usage_ledger = Arc::new(crate::services::llm_usage::LlmUsageLedger::new(usage_db));
    let provider_build_context = crate::providers::ProviderBuildContext::from_hub(&hub);
    let resolved_claude = ResolvedLlmProvider {
        provider_ref: "gw_claude".to_owned(),
        name: "Claude Pool".to_owned(),
        source: "database",
        adapter: "llm_gateway".to_owned(),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: claude_base_url,
        api_key: None,
        gateway_binding: Some(GatewayBinding::Pool(GatewayVendor::Anthropic)),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 1024,
        context_limit_tokens: 128_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".to_owned()],
        muse_options: None,
    };
    let gateway = crate::services::task_flow::ServerModelGateway::new(
        &[resolved_codex, resolved_claude],
        &provider_build_context,
        Some(Arc::clone(&usage_ledger)),
        None,
    );

    let codex_req = ModelRequest {
        provider_id: "gw_codex".to_owned(),
        model_id: "gpt-5-codex".to_owned(),
        system: "You are a helpful coding assistant.".to_owned(),
        messages: vec![ModelMessage::text(ModelRole::User, "check status")],
        tools: Vec::new(),
        params: ModelParams::default(),
        limits: RequestLimits::default(),
    };
    let codex_resp = gateway
        .complete(&codex_req, &CancellationToken::new(), &|_| {})
        .await
        .expect("codex gateway complete");
    assert_eq!(codex_resp.text, "Codex diagnostic & orchestrator OK");
    assert_eq!(codex_resp.usage, Some(orchestrator::ModelUsage::new(45, 9)));
    let usage_report = usage_ledger
        .query(crate::services::llm_usage::UsageFilter {
            since: 0,
            until: i64::MAX,
            bucket: crate::services::llm_usage::UsageBucket::Hour,
            provider_key: Some("gw_codex".into()),
        })
        .await
        .expect("gateway usage report");
    assert_eq!(usage_report.totals.requests, 1);
    assert_eq!(usage_report.totals.input_tokens, 45);
    assert_eq!(usage_report.totals.output_tokens, 9);
    assert_eq!(
        usage_report.by_source[0].source,
        crate::providers::llm::UsageSource::Job
    );

    let claude_events = std::sync::Mutex::new(Vec::new());
    let sink = |ev: StreamEvent| claude_events.lock().unwrap().push(ev);
    let claude_req = ModelRequest {
        provider_id: "gw_claude".to_owned(),
        model_id: "claude-sonnet-4-20250514".to_owned(),
        system: "You are Wiki Root.".to_owned(),
        messages: vec![ModelMessage::text(ModelRole::User, "Search wiki for Rust")],
        tools: vec![ModelTool {
            name: "wiki_search".to_owned(),
            description: "Search wiki".to_owned(),
            input_schema: serde_json::json!({"type":"object"}),
        }],
        params: ModelParams {
            max_output_tokens: Some(512),
            ..Default::default()
        },
        limits: RequestLimits::default(),
    };
    let claude_resp = gateway
        .complete(&claude_req, &CancellationToken::new(), &sink)
        .await
        .expect("claude gateway complete");
    assert_eq!(claude_resp.text, "Đang tra cứu Wiki...");
    assert!(
        claude_resp.usage.is_some(),
        "a response without reported usage carries an estimate for budgeting"
    );
    assert_eq!(claude_resp.tool_calls.len(), 1);
    assert_eq!(claude_resp.tool_calls[0].id, "toolu_01");
    assert_eq!(claude_resp.tool_calls[0].name, "wiki_search");
    assert_eq!(
        claude_resp.tool_calls[0].arguments,
        serde_json::json!({"query": "Rust"})
    );
    let seen_events = claude_events.into_inner().unwrap();
    assert!(seen_events.contains(&StreamEvent::TextDelta("Đang tra cứu Wiki...".to_owned())));
    assert!(seen_events.contains(&StreamEvent::ToolCallReady {
        id: "toolu_01".to_owned(),
        name: "wiki_search".to_owned(),
    }));
}

#[tokio::test]
async fn llm_gateway_provider_executes_muse_chat_vision_image_video_and_rotates_on_quota() {
    use serde_json::json;

    use crate::providers::llm::{
        LlmCapabilityTag, LlmOperation, LlmOutput, MediaPart, ReferenceImage,
        gateway::muse::{
            client::MuseVmTransport,
            tests::{
                FakeMuseVmTransport, FakeStreamTurn, FakeVmAccount, VALID_MP4_BYTES,
                VALID_PNG_BYTES,
            },
        },
    };

    let hub = create_test_hub().await;
    // Register 2 Muse accounts in `pool:muse`
    let acc1 = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse #1".to_owned(),
            cookies: "hatch_sess=s1; hatch_gw=g1; hatch_vml=v1; hatch_native_auth_device=d1"
                .to_owned(),
        })
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        crate::services::llm_gateway::UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("priority 10");

    let _acc2 = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse #2".to_owned(),
            cookies: "hatch_sess=s2; hatch_gw=g2; hatch_vml=v2; hatch_native_auth_device=d2"
                .to_owned(),
        })
        .await
        .expect("acc2");

    // Account 1: returns QuotaExceeded -> puts acc1 into cooldown in LlmGatewayHub
    let vm_acc1 = FakeVmAccount::new(vec![FakeStreamTurn::chat_reply(
        vec!["You've hit your usage limit for this billing period."],
        "You've hit your usage limit for this billing period.",
    )]);

    // Account 2: Chat + ImageGeneration + VideoGeneration turns
    let vm_acc2 = FakeVmAccount::new(vec![
        FakeStreamTurn::chat_reply(
            vec!["Xin chào từ Muse Gateway!"],
            "Xin chào từ Muse Gateway!",
        ),
        FakeStreamTurn::media_reply(
            vec![json!({
                "id": "img-1",
                "kind": "image",
                "image_path": "sandbox:///home/user/out.png"
            })],
            vec![vec![
                json!({"role": "user", "display_text": "prompt"}),
                json!({"role": "assistant", "status": "completed", "display_text": "Here is the image [ALL_MEDIA_ATTACHED]"}),
            ]],
            vec![],
        ),
        FakeStreamTurn::media_reply(
            vec![json!({
                "id": "vid-1",
                "kind": "video",
                "video_path": "sandbox:///home/user/out.mp4"
            })],
            vec![vec![
                json!({"role": "user", "display_text": "prompt"}),
                json!({"role": "assistant", "status": "completed", "display_text": "Here is the video [ALL_MEDIA_ATTACHED]"}),
            ]],
            vec![],
        ),
    ])
    .with_file("/home/user/out.png", VALID_PNG_BYTES.to_vec())
    .with_file("/home/user/out.mp4", VALID_MP4_BYTES.to_vec());

    let transport: Arc<dyn MuseVmTransport> = FakeMuseVmTransport::new(vec![vm_acc1, vm_acc2]);

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Muse),
        model: "muse-chat".to_owned(),
        base_url: None,
        timeout_ms: 10_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: None,
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: None, // defaults to [chat, vision, image, video] for pool:muse
        account_concurrency: Some(2),
        cdp_port: None,
        headless: None,
    };
    let provider = MuseProvider::with_hub_and_muse_transport(&cfg, Arc::clone(&hub), transport)
        .expect("provider");

    assert!(provider.supports_tag(LlmCapabilityTag::Chat));
    assert!(provider.supports_tag(LlmCapabilityTag::Vision));
    assert!(provider.supports_tag(LlmCapabilityTag::Image));
    assert!(provider.supports_tag(LlmCapabilityTag::Video));

    // 1. First Chat call hits acc1 -> QuotaExceeded -> marks acc1 in Cooldown AND automatically retries on acc2 within the same call
    let out_chat = provider
        .execute_operation(LlmOperation::Chat {
            request: LlmRequest::text_turn("hello".to_owned()),
            reasoning: false,
        })
        .await
        .expect("chat automatically fails over from acc1 (QuotaExceeded) to acc2");
    assert_eq!(
        out_chat,
        LlmOutput::Text("Xin chào từ Muse Gateway!".to_owned())
    );
    let views = hub.list_accounts(Some(GatewayVendor::Muse)).await.unwrap();
    let v1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .unwrap();
    assert!(
        v1.cooldown_remaining_secs > 0,
        "acc1 must be in cooldown after QuotaExceeded"
    );

    // 2. ImageGeneration via LlmGatewayProvider (`pool:muse`)
    let out_img = provider
        .execute_operation(LlmOperation::ImageGeneration {
            prompt: "a futuristic robot".to_owned(),
            width: 512,
            height: 512,
            reference_images: vec![ReferenceImage {
                bytes: VALID_PNG_BYTES.to_vec(),
                mime_type: "image/png".to_owned(),
            }],
            transparent_background: false,
        })
        .await
        .expect("image generation via acc2");
    assert_eq!(
        out_img,
        LlmOutput::from_media_parts(
            vec![MediaPart {
                bytes: VALID_PNG_BYTES.to_vec(),
                mime_type: "image/png".to_owned(),
            }],
            Some("Here is the image".to_owned()),
        )
        .unwrap()
    );

    // 3. VideoGeneration via LlmGatewayProvider (`pool:muse`)
    let out_vid = provider
        .execute_operation(LlmOperation::VideoGeneration {
            prompt: "a drone flight".to_owned(),
            width: 1280,
            height: 720,
            duration_secs: 5,
            first_frame: None,
            continuation_key: None,
        })
        .await
        .expect("video generation via acc2");
    assert_eq!(
        out_vid,
        LlmOutput::from_media_parts(
            vec![MediaPart {
                bytes: VALID_MP4_BYTES.to_vec(),
                mime_type: "video/mp4".to_owned(),
            }],
            Some("Here is the video".to_owned()),
        )
        .unwrap()
    );
}

#[tokio::test]
async fn llm_gateway_rejection_does_not_leave_provider_test_busy() {
    use std::collections::HashMap;
    use std::time::Duration;

    use crate::{
        providers::{
            DatabaseRuntimeSnapshot, DatabaseRuntimeState, DatabaseRuntimeStatus, ProviderType,
            RuntimeCatalog,
        },
        services::provider_diagnostic::{
            ProviderDiagnosticError, ProviderDiagnosticLimiter, ProviderDiagnosticService,
            ProviderDiagnosticTarget,
        },
        workers::LlmRuntime,
    };

    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude Reject Test".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start oauth");
    hub.complete_oauth_login(
        &ch.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "code_reject_test".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete oauth");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new().route("/v1/messages", post(|| async { StatusCode::BAD_REQUEST })),
        )
        .await;
    });

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider =
        Arc::new(LlmGatewayProvider::with_hub(&cfg, Arc::clone(&hub)).expect("provider"));

    // With concurrency = 2, only 1 slot is available for Diagnostic workload (total - reserved_voice = 1).
    let registry = Arc::new(RuntimeCatalog {
        llm: HashMap::from([(
            "gw-claude".into(),
            Arc::new(LlmRuntime::new(provider, 2, Duration::from_secs(1))),
        )]),
        ..RuntimeCatalog::default()
    });
    let snapshot = DatabaseRuntimeSnapshot::from_states([(
        "gw-claude".into(),
        DatabaseRuntimeState {
            provider_id: 14,
            desired_revision: 1,
            status: DatabaseRuntimeStatus::Loaded,
            failure: None,
        },
    )]);
    let service = ProviderDiagnosticService::new(
        Arc::clone(&registry),
        Some(Arc::new(snapshot)),
        None,
        ProviderDiagnosticLimiter::new(1),
        Duration::from_secs(1),
    );
    let target = ProviderDiagnosticTarget {
        key: "gw-claude".into(),
        provider_type: ProviderType::Llm,
        desired_revision: 1,
    };

    for _ in 0..2 {
        let operation = registry
            .llm_diagnostic("gw-claude", LlmRequest::text_turn("hello".into()), 1024)
            .expect("llm_diagnostic");
        assert_eq!(
            service
                .execute(target.clone(), operation, Duration::from_millis(500))
                .await
                .err(),
            Some(ProviderDiagnosticError::Failed(
                ProviderDiagnosticFailureCause::Rejected
            ))
        );
    }
    server.abort();
}

#[tokio::test]
async fn llm_gateway_gemini_antigravity_streams_tools_vision_and_auto_refreshes_on_401() {
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::{
        providers::llm::{ChatMessage, LlmOperation, LlmOutput, ToolDefinition},
        services::llm_gateway::GatewayAccountStatus,
    };

    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "LamPhucHai03".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start gemini oauth");
    let acc = hub
        .complete_oauth_login(
            &ch.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gemini_initial_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete gemini oauth");

    let stream_calls = Arc::new(AtomicUsize::new(0));
    let stream_calls_clone = Arc::clone(&stream_calls);

    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let calls = Arc::clone(&stream_calls_clone);
                async move {
                    let call_no = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let ua = headers
                        .get("user-agent")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(ua, "antigravity/hub/2.24.0 darwin/arm64");
                    assert!(
                        headers.get("x-goog-cloud-project").is_none(),
                        "internal project header must not be leaked to upstream"
                    );

                    // Simulate initial token expired (401) -> LlmGatewayProvider must auto-refresh via hub and retry!
                    if auth == "Bearer tok_gemini_gemini_initial_code" {
                        assert_eq!(call_no, 1);
                        return (StatusCode::UNAUTHORIZED, "token expired").into_response();
                    }
                    assert_eq!(auth, "Bearer tok_refreshed_gemini_1");

                    let payload: Value =
                        serde_json::from_slice(&body).expect("antigravity envelope json");
                    assert_eq!(
                        payload.get("project").and_then(Value::as_str),
                        Some("proj_gemini_test")
                    );
                    assert_eq!(
                        payload.get("model").and_then(Value::as_str),
                        Some("gemini-3.8-flash-medium")
                    );
                    assert_eq!(
                        payload.get("userAgent").and_then(Value::as_str),
                        Some("antigravity")
                    );
                    let req_obj = payload.get("request").expect("request object");
                    assert_eq!(
                        req_obj
                            .get("generationConfig")
                            .and_then(|g| g.get("thinkingConfig"))
                            .and_then(|t| t.get("thinkingLevel"))
                            .and_then(Value::as_str),
                        Some("medium")
                    );
                    assert_eq!(
                        req_obj
                            .get("generationConfig")
                            .and_then(|g| g.get("thinkingConfig"))
                            .and_then(|t| t.get("includeThoughts"))
                            .and_then(Value::as_bool),
                        Some(true)
                    );
                    assert!(
                        req_obj
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.starts_with('-'))
                    );
                    assert!(req_obj.get("systemInstruction").is_some());
                    assert!(req_obj.get("tools").is_some());

                    let sse_with_usage = concat!(
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"internal thinking...\",\"thought\":true}]}}]}}\n\n",
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Xin chào từ \"}]}}]}}\n\n",
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Gemini 3.8 Flash!\"},{\"functionCall\":{\"id\":\"call_order_1\",\"name\":\"lookup_order\",\"args\":{\"order_id\":\"ORD-99\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":52,\"candidatesTokenCount\":11,\"cachedContentTokenCount\":20,\"thoughtsTokenCount\":3}}}\n\n"
                    );
                    let sse_without_usage = "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Xin chào từ Gemini 3.8 Flash!\"}]}}]}}\n\n";
                    let sse = if call_no == 2 {
                        sse_with_usage
                    } else {
                        sse_without_usage
                    };
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/v1internal:generateContent",
            post(|headers: HeaderMap, body: axum::body::Bytes| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(auth, "Bearer tok_refreshed_gemini_1");
                let payload: Value = serde_json::from_slice(&body).expect("vision json");
                assert_eq!(
                    payload.get("model").and_then(Value::as_str),
                    Some("gemini-3.8-flash-medium")
                );
                axum::Json(json!({
                    "response": {
                        "candidates": [
                            {
                                "content": {
                                    "role": "model",
                                    "parts": [
                                        { "text": "Ảnh hợp lệ từ Gemini Vision" }
                                    ]
                                }
                            }
                        ]
                    }
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
        model: "Gemini-3.8-flash".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1internal")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(65_000),
        context_limit_tokens: Some(1_000_000),
        reasoning_effort: None,
        temperature_percent: Some(70),
        tags: Some(vec![
            "chat".to_owned(),
            "reasoning".to_owned(),
            "vision".to_owned(),
        ]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&cfg, Arc::clone(&hub)).expect("provider");

    let mut stream = provider
        .stream(LlmRequest {
            messages: vec![
                ChatMessage::System {
                    content: "Bạn là trợ lý AI.".to_owned(),
                },
                ChatMessage::User {
                    content: "Kiểm tra đơn ORD-99".to_owned(),
                },
            ],
            tools: vec![ToolDefinition {
                name: "lookup_order".to_owned(),
                description: "Tra cứu đơn hàng".to_owned(),
                parameters: json!({"type": "object"}),
            }],

            generation: None,
            usage_source: crate::providers::llm::UsageSource::Other,
        })
        .await
        .expect("stream succeeds after reactive 401 token refresh");

    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut usage_events = Vec::new();
    while let Some(ev) = stream.next().await {
        match ev.expect("stream event") {
            LlmEvent::Activity => {}
            LlmEvent::TextDelta(delta) => text.push_str(&delta),
            LlmEvent::ToolCall(tc) => tool_calls.push(tc),
            LlmEvent::Usage(usage) => usage_events.push(usage),
            LlmEvent::Finished => break,
        }
    }
    assert_eq!(text, "Xin chào từ Gemini 3.8 Flash!");
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].id, "call_order_1");
    assert_eq!(tool_calls[0].name, "lookup_order");
    assert_eq!(tool_calls[0].arguments, json!({"order_id": "ORD-99"}));
    assert_eq!(usage_events.len(), 1);
    assert_eq!(usage_events[0].input_tokens, 52);
    assert_eq!(usage_events[0].output_tokens, 11);
    assert_eq!(usage_events[0].cached_input_tokens, Some(20));
    assert_eq!(usage_events[0].reasoning_tokens, Some(3));
    assert_eq!(stream_calls.load(Ordering::SeqCst), 2);

    let mut stream_without_usage = provider
        .stream(LlmRequest {
            messages: vec![
                ChatMessage::System {
                    content: "Bạn là trợ lý AI.".to_owned(),
                },
                ChatMessage::User {
                    content: "no metadata".to_owned(),
                },
            ],
            tools: vec![ToolDefinition {
                name: "lookup_order".to_owned(),
                description: "Tra cứu đơn hàng".to_owned(),
                parameters: json!({"type": "object"}),
            }],

            generation: None,
            usage_source: crate::providers::llm::UsageSource::Other,
        })
        .await
        .expect("second Gemini stream");
    let mut second_usage_count = 0;
    while let Some(event) = stream_without_usage.next().await {
        if matches!(event.expect("event"), LlmEvent::Usage(_)) {
            second_usage_count += 1;
        }
    }
    assert_eq!(second_usage_count, 0, "absent metadata remains unknown");
    assert_eq!(stream_calls.load(Ordering::SeqCst), 3);

    // Account must remain Active (not ReauthRequired) after reactive token refresh succeeded
    let views = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list accounts");
    let view = views
        .iter()
        .find(|a| a.account_key == acc.account_key)
        .expect("gemini account");
    assert_eq!(view.status, GatewayAccountStatus::Active);

    // Verify Vision execution via v1internal:generateContent
    let vision_out = provider
        .execute_operation(LlmOperation::Vision {
            prompt: "Mô tả ảnh".to_owned(),
            image_bytes: vec![1, 2, 3, 4],
            mime_type: "image/png".to_owned(),
        })
        .await
        .expect("gemini vision");
    assert_eq!(
        vision_out,
        LlmOutput::Text("Ảnh hợp lệ từ Gemini Vision".to_owned())
    );
}

#[tokio::test]
async fn llm_gateway_vision_pool_preserves_rate_limited_after_all_accounts() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hub = create_test_hub().await;
    for (label, code) in [
        ("Vision pool #1", "vision_pool_1"),
        ("Vision pool #2", "vision_pool_2"),
    ] {
        let challenge = hub
            .start_oauth_login(StartOAuthLoginRequest {
                vendor: GatewayVendor::Anthropic,
                label: label.to_owned(),
                redirect_uri: None,
            })
            .await
            .expect("start Anthropic login");
        hub.complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: code.to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete Anthropic login");
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let route_calls = Arc::clone(&calls);
    let app = Router::new()
        .route(
            "/v1/messages",
            post(move |State(calls): State<Arc<AtomicUsize>>| async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "30")],
                    "rate limited",
                )
            }),
        )
        .with_state(route_calls);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(256),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["vision".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&config, Arc::clone(&hub)).expect("provider");

    let error = provider
        .execute_operation(LlmOperation::Vision {
            prompt: "describe this".to_owned(),
            image_bytes: vec![1, 2, 3],
            mime_type: "image/png".to_owned(),
        })
        .await
        .expect_err("both accounts are rate limited");
    assert!(matches!(
        error,
        LlmError::RateLimited {
            retry_after_secs: Some(30)
        }
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn llm_gateway_vision_account_reauth_maps_to_unauthorized() {
    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Vision reauth account".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Anthropic login");
    let account = hub
        .complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "vision_reauth_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete Anthropic login");
    hub.report_outcome(
        &account.account_key,
        crate::services::llm_gateway::GatewayCallOutcome::Unauthorized,
    );

    let config = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Account(account.account_key),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: None,
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(256),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["vision".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&config, Arc::clone(&hub)).expect("provider");

    let error = provider
        .execute_operation(LlmOperation::Vision {
            prompt: "describe this".to_owned(),
            image_bytes: vec![1, 2, 3],
            mime_type: "image/png".to_owned(),
        })
        .await
        .expect_err("account requires reauthentication");
    assert!(matches!(error, LlmError::Unauthorized));
}

#[tokio::test]
async fn concurrent_gateway_calls_keep_their_own_error_details() {
    use tokio::sync::Barrier;

    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Parallel detail account".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Codex login");
    let account = hub
        .complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "parallel_detail_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete Codex login");

    let barrier = Arc::new(Barrier::new(2));
    let route_barrier = Arc::clone(&barrier);
    let app = Router::new()
        .route(
            "/backend-api/codex/responses",
            post(
                move |State(barrier): State<Arc<Barrier>>, body: axum::body::Bytes| async move {
                    let request: serde_json::Value =
                        serde_json::from_slice(&body).expect("request JSON");
                    let detail = request["input"][0]["content"][0]["text"]
                        .as_str()
                        .expect("user input")
                        .to_owned();
                    barrier.wait().await;
                    let body = serde_json::json!({
                        "error": {"code": "request_rejected", "message": format!("detail {detail}")}
                    });
                    (StatusCode::BAD_REQUEST, body.to_string())
                },
            ),
        )
        .with_state(route_barrier);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Account(account.account_key.clone()),
        model: "gpt-5.6-terra".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(256),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&config, Arc::clone(&hub)).expect("provider");

    let first_request = LlmRequest::text_turn("A".to_owned());
    let second_request = LlmRequest::text_turn("B".to_owned());
    let (first, second) = tokio::join!(
        provider.open_chat_stream_call(&config, &first_request, false),
        provider.open_chat_stream_call(&config, &second_request, false),
    );
    let first_detail = first
        .expect_err("first call is rejected")
        .detail
        .expect("first call detail");
    let second_detail = second
        .expect_err("second call is rejected")
        .detail
        .expect("second call detail");

    assert!(first_detail.contains("detail A"), "{first_detail}");
    assert!(second_detail.contains("detail B"), "{second_detail}");
}

#[tokio::test]
async fn llm_gateway_gemini_403_does_not_mark_upstream_unauthorized_and_pool_fails_over() {
    use crate::services::llm_gateway::{
        GatewayAccountStatus, GatewayCallOutcome, UpdateGatewayAccountPatch,
    };

    let hub = create_test_hub().await;

    let ch1 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "Gemini Pro (Unverified)".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch1");
    let acc1 = hub
        .complete_oauth_login(
            &ch1.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gem_code_1".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("set acc1 priority 10");

    let ch2 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "Gemini Plus (Verified)".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch2");
    let acc2 = hub
        .complete_oauth_login(
            &ch2.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gem_code_2".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc2");

    let forbidden_tok = "Bearer tok_gemini_gem_code_1".to_string();
    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(
                |State(bad_tok): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if auth == bad_tok {
                        return (
                            StatusCode::FORBIDDEN,
                            [("content-type", "application/json")],
                            r#"{"error":{"code":403,"message":"Verify your account to continue.","status":"PERMISSION_DENIED"}}"#,
                        )
                            .into_response();
                    }
                    let sse = "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Phản hồi từ tài khoản thứ hai\"}]}}]}}\n\ndata: [DONE]\n\n";
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(forbidden_tok);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Direct account call to acc1 (403 PERMISSION_DENIED) must return Rejected WITHOUT marking acc1 as ReauthRequired / upstream_unauthorized
    let direct_cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Account(acc1.account_key.clone()),
        model: "gemini-3.8-flash-medium".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let direct_provider =
        LlmGatewayProvider::with_hub(&direct_cfg, Arc::clone(&hub)).expect("direct provider");
    let err = match direct_provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
    {
        Ok(_) => panic!("403 account should reject"),
        Err(e) => e,
    };
    assert_eq!(err, crate::providers::llm::LlmError::Rejected);

    let views = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list");
    let v1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .expect("v1");
    assert_eq!(v1.status, GatewayAccountStatus::Active);
    assert_eq!(v1.last_error, None);

    // 2. Pool call (`pool:gemini`) hits acc1 (403) and automatically fails over to acc2 (200 OK)
    let pool_cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
        model: "gemini-3.8-flash-medium".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let pool_provider =
        LlmGatewayProvider::with_hub(&pool_cfg, Arc::clone(&hub)).expect("pool provider");
    let mut stream = pool_provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("pool fails over from 403 acc1 to acc2");
    let mut out = String::new();
    while let Some(ev) = stream.next().await {
        match ev.expect("ev") {
            LlmEvent::TextDelta(d) => out.push_str(&d),
            LlmEvent::Finished => break,
            _ => {}
        }
    }
    assert_eq!(out, "Phản hồi từ tài khoản thứ hai");

    // 3. Account Health remains reauth-required until a credential change or explicit Admin action.
    hub.report_outcome(&acc1.account_key, GatewayCallOutcome::Unauthorized);
    let disabled_view = hub
        .update_account(
            &acc1.account_key,
            UpdateGatewayAccountPatch {
                label: None,
                enabled: Some(false),
                priority: None,
            },
        )
        .await
        .expect("disable acc1");
    assert_eq!(disabled_view.status, GatewayAccountStatus::Disabled);
    assert_eq!(disabled_view.last_error, None);
    let enabled_view = hub
        .update_account(
            &acc1.account_key,
            UpdateGatewayAccountPatch {
                label: None,
                enabled: Some(true),
                priority: None,
            },
        )
        .await
        .expect("enable acc1 clears observed unauthorized");
    assert_eq!(enabled_view.status, GatewayAccountStatus::Active);
    assert_eq!(enabled_view.last_error, None);

    hub.report_outcome(&acc2.account_key, GatewayCallOutcome::Unauthorized);
    let _quota = hub
        .get_account_quota(&acc2.account_key, true)
        .await
        .expect("quota fetch succeeds");
    let views_after = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list after");
    let v2_after = views_after
        .iter()
        .find(|a| a.account_key == acc2.account_key)
        .expect("v2");
    assert_eq!(v2_after.status, GatewayAccountStatus::ReauthRequired);
    assert_eq!(
        v2_after.last_error.as_deref(),
        Some("upstream_unauthorized")
    );

    let cleared_view = hub
        .clear_cooldown(&acc2.account_key)
        .await
        .expect("explicit Admin clear resets Account Health");
    assert_eq!(cleared_view.status, GatewayAccountStatus::Active);
    assert_eq!(cleared_view.last_error, None);
}

#[tokio::test]
async fn llm_gateway_codex_reasoning_activity() {
    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Codex Activity".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start codex");
    hub.complete_oauth_login(
        &ch.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "codex_act_1".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete codex");

    let app = Router::new().route(
        "/backend-api/codex/responses",
        post(|| async move {
            let sse = concat!(
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"thinking step 1\"}\n\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Ket qua\"}\n\n",
                "data: [DONE]\n\n"
            );
            (
                StatusCode::OK,
                [("content-type", "text/event-stream")],
                sse,
            )
                .into_response()
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
        model: "gpt-5.3-codex".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&cfg, Arc::clone(&hub)).expect("provider");
    let mut stream = provider
        .stream(LlmRequest::text_turn("hello".to_owned()))
        .await
        .expect("open stream");

    let mut events = Vec::new();
    while let Some(ev) = stream.next().await {
        let ev = ev.expect("event");
        let is_done = matches!(ev, LlmEvent::Finished);
        events.push(ev);
        if is_done {
            break;
        }
    }
    assert!(
        events.contains(&LlmEvent::Activity),
        "reasoning SSE event must emit LlmEvent::Activity"
    );
    assert!(events.contains(&LlmEvent::TextDelta("Ket qua".to_owned())));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, LlmEvent::Usage(_))),
        "Codex streams without response usage must leave usage unknown"
    );
}

fn late_bound_account_config(account_key: impl Into<String>) -> LlmGatewayConfig {
    LlmGatewayConfig {
        gateway_binding: GatewayBinding::Account(account_key.into()),
        model: "chat-model".to_owned(),
        base_url: None,
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: None,
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: None,
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    }
}

#[tokio::test]
async fn gateway_factory_selects_muse_for_known_account_binding() {
    let hub = create_test_hub().await;
    let account = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse factory selection".to_owned(),
            cookies: SINGLE_COOKIE.to_owned(),
        })
        .await
        .expect("import Muse account");
    let gateway_config = late_bound_account_config(account.account_key.clone());
    let provider = GatewayProvider::with_hub(&gateway_config, Arc::clone(&hub))
        .expect("factory builds a provider for known Muse account");
    assert!(matches!(provider, GatewayProvider::Muse(_)));
    assert!(!provider.supports_tools());
    assert!(provider.agent_task().is_some());

    let openai_config = crate::config::OpenAiConfig {
        gateway_binding: Some(GatewayBinding::Account(account.account_key)),
        ..Default::default()
    };
    let openai_provider =
        GatewayProvider::from_openai_config_with_leases(&openai_config, hub.leases())
            .expect("OpenAI gateway factory uses the same vendor selection");
    assert!(matches!(openai_provider, GatewayProvider::Muse(_)));
}

#[tokio::test]
async fn unknown_account_binding_builds_and_rejects_calls_until_records_exist() {
    let hub = create_test_hub().await;
    let provider = GatewayProvider::with_hub(&late_bound_account_config("account:a"), hub)
        .expect("unknown account binding must not block provider construction");

    assert!(provider.supports_tools());
    assert!(provider.agent_task().is_none());
    assert!(provider.durable_media().is_none());
    let result = provider
        .stream(LlmRequest::text_turn("hello".to_owned()))
        .await;
    assert!(matches!(result, Err(LlmError::Rejected)));
}

#[tokio::test]
async fn late_bound_account_reloads_into_muse_provider_and_calls_it() {
    let hub = create_test_hub().await;
    let account = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse late-bound test".to_owned(),
            cookies: SINGLE_COOKIE.to_owned(),
        })
        .await
        .expect("import Muse account");
    let leases = hub.leases();
    leases.replace_records(crate::services::llm_gateway::leases::GatewayRecords::default());

    let fake_account = FakeVmAccount::new(vec![FakeStreamTurn::chat_reply(
        vec!["Muse response"],
        "Muse response",
    )]);
    let transport = FakeMuseVmTransport::new(vec![fake_account]);
    let provider = GatewayProvider::with_hub_and_muse_transport(
        &late_bound_account_config(account.account_key),
        Arc::clone(&hub),
        transport,
    )
    .expect("late-bound provider");

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("before reload".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
    hub.reload_snapshot().await.expect("reload account records");
    assert!(!provider.supports_tools());
    assert!(provider.agent_task().is_some());

    let mut stream = provider
        .stream(LlmRequest::text_turn("after reload".to_owned()))
        .await
        .expect("route through Muse provider after reload");
    let mut output = String::new();
    while let Some(event) = stream.next().await {
        if let LlmEvent::TextDelta(delta) = event.expect("stream event") {
            output.push_str(&delta);
        }
    }
    assert_eq!(output, "Muse response");
}

#[tokio::test]
async fn account_binding_rejects_a_replacement_account_with_another_vendor() {
    let hub = create_test_hub().await;
    let account = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "HTTP binding replacement test".to_owned(),
            cookies: SINGLE_COOKIE.to_owned(),
        })
        .await
        .expect("import test account");
    let leases = hub.leases();
    let mut records = leases.records.read().unwrap().clone();
    let mut recreated = records.accounts.remove(&account.account_key).unwrap();
    recreated.vendor = GatewayVendor::Anthropic;
    records
        .accounts
        .insert(account.account_key.clone(), recreated.clone());
    records.rebuild_vendor_index();
    leases.replace_records(records);

    let provider = GatewayHttpProvider::with_hub(
        &late_bound_account_config(account.account_key.clone()),
        Arc::clone(&hub),
    )
    .expect("known HTTP vendor binds the HTTP provider");

    let mut records = leases.records.read().unwrap().clone();
    records.accounts.remove(&account.account_key);
    records.rebuild_vendor_index();
    leases.replace_records(records);
    recreated.vendor = GatewayVendor::Gemini;
    let mut records = crate::services::llm_gateway::leases::GatewayRecords::default();
    records.accounts.insert(account.account_key, recreated);
    records.rebuild_vendor_index();
    leases.replace_records(records);

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("wrong vendor".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
}

#[tokio::test]
async fn llm_gateway_http_generation_overrides_are_clamped_once_in_upstream_body() {
    use crate::providers::llm::GenerationOverrides;
    use std::sync::Mutex;

    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude gen".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch");
    hub.complete_oauth_login(
        &ch.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "code_gen".to_owned(),
            state: None,
        },
    )
    .await
    .expect("acc");

    let captured: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(bodies): State<Arc<Mutex<Vec<serde_json::Value>>>>,
                 axum::Json(body): axum::Json<serde_json::Value>| async move {
                    bodies.lock().unwrap().push(body);
                    let sse = concat!(
                        "event: message_start\n",
                        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
                        "event: message_stop\n",
                        "data: {\"type\":\"message_stop\"}\n\n"
                    );
                    (StatusCode::OK, [("content-type", "text/event-stream")], sse)
                },
            ),
        )
        .with_state(Arc::clone(&captured));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = LlmGatewayConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: Some(40),
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = LlmGatewayProvider::with_hub(&cfg, Arc::clone(&hub)).expect("provider");

    let overridden = LlmRequest {
        generation: Some(GenerationOverrides {
            max_tokens: Some(9_999),
            temperature_percent: Some(70),
            reasoning_effort: None,
        }),
        ..LlmRequest::text_turn("hi".to_owned())
    };
    for request in [overridden, LlmRequest::text_turn("hi".to_owned())] {
        let mut stream = provider.stream(request).await.expect("stream");
        while let Some(event) = stream.next().await {
            event.expect("event");
        }
    }

    let bodies = captured.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2);
    // Override bị kẹp về max_tokens của Pool Model; temperature theo override.
    assert_eq!(bodies[0]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[0]["temperature"].as_f64().unwrap() - 0.7).abs() < 1e-6);
    // Không override: body theo config như trước.
    assert_eq!(bodies[1]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[1]["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
}

#[test]
fn summarize_error_body_keeps_google_error_reason() {
    let body = r#"{"error":{"code":429,"message":"Resource has been exhausted (e.g. check quota).","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"MODEL_CAPACITY_EXHAUSTED"}]}}"#;
    assert_eq!(
        super::provider::summarize_error_body(body),
        "error: Resource has been exhausted (e.g. check quota). (reason=MODEL_CAPACITY_EXHAUSTED)"
    );
}
