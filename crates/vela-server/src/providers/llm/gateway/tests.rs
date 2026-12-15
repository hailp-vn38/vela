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

pub(super) async fn create_test_hub() -> Arc<LlmGatewayHub> {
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
        gateway_model: None,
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
        gateway_model: None,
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
