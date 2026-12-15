use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router, body::Bytes, extract::State, http::StatusCode, response::IntoResponse, routing::post,
};
use futures_util::StreamExt;
use tokio::net::TcpListener;
use url::Url;

use super::{Backend, GatewayLlmProvider};
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{
        AgentOutputKind, AgentTaskError, AgentTurnAction, AgentTurnRequest, GenerationOverrides,
        LlmCapabilityTag, LlmError, LlmOperation, LlmProvider, LlmRequest, OperationJournal,
        muse::client::{MuseVmReceiver, MuseVmSender, MuseVmTransport, VmError},
    },
    test_hub::create_test_hub_with_pool,
};
use orchestrator::{OperationUpdate, ToolOperation, ToolOperationStatus};
use ::llm_gateway::{
    GatewayModelSettings, GatewayModels, GatewayVendor, ImportCookieAccountRequest, LlmGatewayHub,
    ModelRef, OAuthCallbackSubmission, StartOAuthLoginRequest,
};

const CLAUDE: &str = "claude-sonnet-4-20250514";

const ANTHROPIC_SSE: &str = concat!(
    "event: message_start\n",
    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
    "event: message_stop\n",
    "data: {\"type\":\"message_stop\"}\n\n"
);

fn config(
    model: &ModelRef,
    tags: &[&str],
    account_concurrency: Option<usize>,
) -> GatewayModelConfig {
    GatewayModelConfig {
        binding: model.binding(),
        model: model.model().to_owned(),
        base_url: None,
        timeout_ms: 300_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(4_096),
        context_limit_tokens: Some(128_000),
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(tags.iter().map(|tag| (*tag).to_owned()).collect()),
        account_concurrency,
    }
}

/// Seeds one catalog row and returns the hub that serves it.
async fn hub_with_row(settings: GatewayModelSettings) -> Arc<LlmGatewayHub> {
    let (hub, pool) = create_test_hub_with_pool().await;
    GatewayModels::new(Some(pool))
        .create(settings)
        .await
        .expect("model row");
    hub
}

/// Seeds the catalog row of the Claude model that the facade serves, and returns the hub. The
/// facade reads the output cap and the temperature from the row, not from the provider config.
async fn hub_serving_claude() -> Arc<LlmGatewayHub> {
    hub_with_row(GatewayModelSettings {
        max_tokens: Some(512),
        temperature_percent: Some(40),
        ..GatewayModelSettings::new(
            ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref"),
            "Claude gateway model".to_owned(),
        )
    })
    .await
}

/// A Muse transport that counts its connection attempts and refuses each one.
struct CountingMuseTransport {
    connects: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl MuseVmTransport for CountingMuseTransport {
    async fn connect(
        &self,
        _wss_url: &str,
    ) -> Result<(Box<dyn MuseVmSender>, Box<dyn MuseVmReceiver>), VmError> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        Err(VmError::Transport(
            "test transport refuses every connection".to_owned(),
        ))
    }
}

/// Logs one Anthropic account into the hub, so a call can lease it.
async fn anthropic_account(hub: &LlmGatewayHub, code: &str) {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude gateway model".to_owned(),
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

/// A fake Anthropic upstream that records every request body it receives.
async fn start_upstream(bodies: Arc<Mutex<Vec<serde_json::Value>>>) -> Url {
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(bodies): State<Arc<Mutex<Vec<serde_json::Value>>>>, body: Bytes| async move {
                    bodies
                        .lock()
                        .expect("capture lock")
                        .push(serde_json::from_slice(&body).expect("upstream JSON body"));
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        ANTHROPIC_SSE,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(bodies);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Url::parse(&format!("http://{addr}/v1")).expect("upstream url")
}

#[test]
fn muse_model_is_built_as_muse_with_its_account_concurrency() {
    let model = ModelRef::parse("mu/muse-image").expect("model ref");
    let config = config(&model, &["chat", "vision", "image", "video"], Some(3));

    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::isolated())
        .expect("muse provider");

    let Backend::Muse(muse) = &provider.backend else {
        panic!("a mu/* ref is served by MuseProvider");
    };
    assert_eq!(muse.config.account_concurrency, Some(3));
    assert!(provider.agent_task().is_some());
    assert!(provider.durable_media().is_some());
    assert!(provider.supports_tag(LlmCapabilityTag::Image));
}

#[test]
fn other_vendors_call_the_facade_and_have_no_muse_task_or_media() {
    let model = ModelRef::parse("cx/gpt-6-luna").expect("model ref");
    let config = config(&model, &["chat"], None);

    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::isolated())
        .expect("facade provider");

    assert!(matches!(provider.backend, Backend::Facade(_)));
    assert!(provider.agent_task().is_none());
    assert!(provider.durable_media().is_none());
    assert!(provider.supports_tag(LlmCapabilityTag::Chat));
    assert!(!provider.supports_tag(LlmCapabilityTag::Audio));
}

/// G1: a `gateway:` call sends the row's model and output cap upstream, as the wire tests expect.
/// The literal values come from the row, not from the caller.
#[tokio::test]
async fn g1_gateway_model_call_sends_the_row_model_and_limits_upstream() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "g1_code").await;
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        max_tokens: Some(512),
        tags: Some(vec!["chat".to_owned()]),
        ..config(&model, &["chat"], None)
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    let mut stream = provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("provider call");
    while stream.next().await.is_some() {}

    let upstream = bodies.lock().expect("capture lock");
    assert_eq!(upstream.len(), 1, "the call reaches the upstream once");
    assert_eq!(upstream[0]["model"], CLAUDE);
    assert_eq!(upstream[0]["max_tokens"], 512);
}

#[tokio::test]
async fn gateway_model_generation_overrides_are_clamped_once_in_upstream_body() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "code_gen").await;
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        max_tokens: Some(512),
        temperature_percent: Some(40),
        ..config(&model, &["chat"], None)
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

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

    let bodies = bodies.lock().expect("capture lock").clone();
    assert_eq!(bodies.len(), 2);
    // An override is clamped to the model's max_tokens, and its temperature is used.
    assert_eq!(bodies[0]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[0]["temperature"].as_f64().unwrap() - 0.7).abs() < 1e-6);
    // Without an override the body follows the row.
    assert_eq!(bodies[1]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[1]["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
}

#[tokio::test]
async fn a_replacement_account_of_another_vendor_is_rejected_by_the_gateway_model() {
    let hub = hub_serving_claude().await;
    let account = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Gateway model vendor lock".to_owned(),
            cookies: "hatch_sess=s1; hatch_gw=g1; hatch_vml=v1; hatch_native_auth_device=d1"
                .to_owned(),
        })
        .await
        .expect("import test account");
    let leases = hub.leases();
    // The account is recorded as Anthropic, which is the vendor the model is bound to.
    let mut records = leases.records_snapshot();
    let mut recorded = records.accounts.remove(&account.account_key).unwrap();
    recorded.vendor = GatewayVendor::Anthropic;
    records
        .accounts
        .insert(account.account_key.clone(), recorded.clone());
    records.rebuild_vendor_index();
    leases.replace_records(records);

    let model = ModelRef::parse(&format!("cc/{CLAUDE}@{}", account.account_key)).expect("ref");
    let provider = GatewayLlmProvider::new(
        &model,
        &config(&model, &["chat"], None),
        &ProviderBuildContext::from_hub(&hub),
    )
    .expect("provider bound to the Anthropic account");

    // The account is swapped for one of another vendor after the provider is built.
    let mut records = leases.records_snapshot();
    records.accounts.remove(&account.account_key);
    records.rebuild_vendor_index();
    leases.replace_records(records);
    recorded.vendor = GatewayVendor::Gemini;
    let mut records = ::llm_gateway::GatewayRecords::default();
    records.accounts.insert(account.account_key, recorded);
    records.rebuild_vendor_index();
    leases.replace_records(records);

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("wrong vendor".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
}

/// G5 for Muse: a disabled model is refused before any Muse connection, on both entry points.
#[tokio::test]
async fn g5_disabled_muse_model_is_refused_before_the_muse_transport() {
    let model = ModelRef::parse("mu/muse-chat").expect("model ref");
    let hub = hub_with_row(GatewayModelSettings {
        enabled: false,
        ..GatewayModelSettings::new(model.clone(), "Muse chat".to_owned())
    })
    .await;
    let connects = Arc::new(AtomicUsize::new(0));
    let transport = Arc::new(CountingMuseTransport {
        connects: Arc::clone(&connects),
    });
    let provider = GatewayLlmProvider::new_with_muse_transport(
        &model,
        &config(&model, &["chat"], None),
        &ProviderBuildContext::from_hub(&hub),
        transport,
    )
    .expect("muse provider");

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("hi".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
    assert!(matches!(
        provider
            .execute_operation(LlmOperation::Chat {
                request: LlmRequest::text_turn("hi".to_owned()),
                reasoning: false,
            })
            .await,
        Err(LlmError::Rejected)
    ));
    let media = provider.durable_media().expect("a Muse model exposes durable media");
    let video = LlmOperation::VideoGeneration {
        prompt: "a cat".to_owned(),
        width: 640,
        height: 360,
        duration_secs: 4,
        first_frame: None,
        continuation_key: None,
    };
    assert!(matches!(
        media.submit(&video, None, &NullJournal).await,
        Err(LlmError::Rejected)
    ));
    let task = provider.agent_task().expect("a Muse model exposes its agent task");
    let progress = |_: &str| {};
    assert!(matches!(
        task.run_turn(&refused_turn(), &NullJournal, &progress).await,
        Err(AgentTaskError::Rejected(_))
    ));
    assert_eq!(
        connects.load(Ordering::SeqCst),
        0,
        "a refused model never reaches the Muse transport"
    );
}

/// A journal that accepts every update, for calls that must be refused before writing to it.
struct NullJournal;

#[async_trait::async_trait]
impl OperationJournal for NullJournal {
    async fn record(&self, _update: OperationUpdate) -> Result<(), LlmError> {
        Ok(())
    }
}

fn refused_turn() -> AgentTurnRequest {
    AgentTurnRequest {
        session_key: "g5_refused".to_owned(),
        action: AgentTurnAction::Send {
            prompt: "hi".to_owned(),
            output: AgentOutputKind::Message,
            filename: None,
        },
        wait_slice: Duration::from_secs(60),
        operation: ToolOperation {
            id: "g5-op".to_owned(),
            invocation_id: "g5-inv".to_owned(),
            provider_ref: None,
            account_key: None,
            remote_session_id: None,
            continuation_key: None,
            batch_index: 0,
            repairs_used: 0,
            batch_paths_json: None,
            user_turns_before: None,
            request_json: Some("{}".to_owned()),
            status: ToolOperationStatus::Submitting,
            artifact_ids_json: None,
            result_json: None,
            remote_deleted_at: None,
            last_activity_at: 0,
            deadline_at: i64::MAX,
            created_at: 0,
        },
    }
}

/// G5 for the other vendors: a disabled model is refused before the facade leases an account, so
/// the upstream never sees the call.
#[tokio::test]
async fn g5_disabled_model_is_refused_before_upstream() {
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let hub = hub_with_row(GatewayModelSettings {
        enabled: false,
        ..GatewayModelSettings::new(model.clone(), "Claude gateway model".to_owned())
    })
    .await;
    anthropic_account(&hub, "g5_disabled").await;
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        ..config(&model, &["chat"], None)
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("hi".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
    assert!(
        bodies.lock().expect("capture lock").is_empty(),
        "a refused model reaches no upstream"
    );
}
