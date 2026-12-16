use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Json, Router, http::HeaderMap, routing::post};
use orchestrator::{
    AgentDefinition, CallerContext, HostTool, ModelGateway, Orchestrator, OrchestratorConfig,
    RunStatus, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher},
    providers::{
        ProviderBuildContext, config_catalog::ProviderRef, llm::metered::LlmOutcomeObserver,
    },
    services::{
        llm_usage::{LlmUsageLedger, UsageBucket, UsageFilter},
        provider::health::{HealthSignal, HealthSignalKind},
    },
};
use ::llm_gateway::{
    FakeOAuthVendorDriver, GatewayModelSettings, GatewayModels, GatewayVendor, LlmGatewayHub,
    ModelRef, OAuthVendorDriver, StartOAuthLoginRequest,
};

use super::{TEXT_STREAM, TOOL_STREAM, build, provider, request, serve, sse_router};

#[derive(Default)]
struct Observed(Mutex<Vec<(String, HealthSignalKind)>>);

impl LlmOutcomeObserver for Observed {
    fn observe(&self, provider: &ProviderRef, signal: HealthSignal) {
        self.0
            .lock()
            .unwrap()
            .push((provider.public_key(), signal.kind));
    }
}

#[tokio::test]
async fn gateway_model_route_uses_lease_and_records_usage() {
    let database = test_database().await;
    let vendor = GatewayVendor::GithubCopilot;
    let driver = Arc::new(FakeOAuthVendorDriver::new(vendor));
    driver.set_device_ready(true);
    let drivers = BTreeMap::from([(vendor, driver as Arc<dyn OAuthVendorDriver>)]);
    let hub = Arc::new(LlmGatewayHub::with_drivers(
        Some(database.pool().clone()),
        Arc::new(CredentialCipher::new(1, &[0x42; 32]).unwrap()),
        drivers,
    ));
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor,
            label: "Ticket 20 fake account".into(),
            redirect_uri: None,
        })
        .await
        .unwrap();
    hub.poll_oauth_login(&challenge.session_id).await.unwrap();
    let model = ModelRef::parse("gh/gpt-test").unwrap();
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings::new(
            model.clone(),
            "GPT test".to_owned(),
        ))
        .await
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let app = Router::new().route("/v1/chat/completions", post(move |headers: HeaderMap| {
        let seen = Arc::clone(&seen);
        async move {
            assert!(headers.get("authorization").unwrap().to_str().unwrap().starts_with("Bearer "));
            let sse = if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                concat!(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"gateway text\"}}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":24,\"completion_tokens\":6}}\n\n",
                    "data: [DONE]\n\n",
                )
            } else {
                "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n"
            };
            ([("content-type", "text/event-stream")], sse)
        }
    }));
    let mut entry = provider(serve(app).await);
    entry.provider_ref = format!("gateway:{model}");
    entry.adapter = "gateway".into();
    entry.api_key = None;
    entry.model = model.model().to_owned();
    entry.gateway_model = Some(model.clone());
    let ledger = Arc::new(LlmUsageLedger::new(database));
    let observed = Arc::new(Observed::default());
    let gateway = super::super::ServerModelGateway::new(
        &[entry],
        &ProviderBuildContext::from_hub(&hub),
        Some(ledger.clone()),
        Some(observed.clone()),
    );
    let mut request = request();
    request.provider_id = format!("gateway:{model}");
    let completed = gateway
        .complete(&request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap();
    assert_eq!(completed.text, "gateway text");
    assert_eq!(completed.usage, Some(orchestrator::ModelUsage::new(24, 6)));
    let truncated = gateway
        .complete(&request, &CancellationToken::new(), &|_| {})
        .await;
    assert_eq!(truncated, Err(orchestrator::GatewayError::Protocol));
    let report = usage_report(&ledger, request.provider_id.clone()).await;
    assert_eq!(report.totals.requests, 2);
    assert_eq!(report.totals.failed_requests, 1);
    assert_eq!(report.totals.input_tokens, 24);
    assert_eq!(report.totals.output_tokens, 6);
    assert_eq!(
        *observed.0.lock().unwrap(),
        [
            (request.provider_id.clone(), HealthSignalKind::Success),
            (request.provider_id, HealthSignalKind::UpstreamError),
        ]
    );
}

#[tokio::test]
async fn direct_route_records_usage_and_provider_health() {
    let ledger = Arc::new(LlmUsageLedger::new(test_database().await));
    let observed = Arc::new(Observed::default());
    let gateway = super::super::ServerModelGateway::new(
        &[provider(serve(sse_router(TEXT_STREAM)).await)],
        &ProviderBuildContext::isolated(),
        Some(ledger.clone()),
        Some(observed.clone()),
    );
    let request = request();
    gateway
        .complete(&request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap();
    let report = usage_report(&ledger, request.provider_id.clone()).await;
    assert_eq!(report.totals.requests, 1);
    assert_eq!(report.totals.usage_unknown, 1);
    assert_eq!(
        *observed.0.lock().unwrap(),
        [(request.provider_id, HealthSignalKind::Success)]
    );
}

async fn test_database() -> Database {
    Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .unwrap()
}

async fn usage_report(
    ledger: &LlmUsageLedger,
    provider_key: String,
) -> crate::services::llm_usage::UsageReport {
    ledger
        .query(UsageFilter {
            since: 0,
            until: i64::MAX,
            bucket: UsageBucket::Hour,
            provider_key: Some(provider_key),
        })
        .await
        .unwrap()
}

struct Echo;

#[async_trait::async_trait]
impl HostTool for Echo {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "echo".into(),
            description: "Echo the input".into(),
            input_schema: json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutcome, ToolError> {
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: input["text"].as_str().unwrap().to_owned(),
            metadata: Value::Null,
        })
    }
}

#[tokio::test]
async fn orchestrator_turn_dispatches_the_tool_and_returns_the_followup() {
    let app = Router::new().route(
        "/v1/responses",
        post(|Json(body): Json<Value>| async move {
            assert!(
                body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == "echo")
            );
            let output = body["input"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["type"] == "function_call_output");
            let sse = if let Some(output) = output {
                assert_eq!(output["call_id"], "call-1");
                assert_eq!(output["output"], "hi");
                TEXT_STREAM
            } else {
                TOOL_STREAM
            };
            ([("content-type", "text/event-stream")], sse)
        }),
    );
    let entry = provider(serve(app).await);
    let dir = tempfile::tempdir().unwrap();
    let agent = AgentDefinition::new("agent", &entry.provider_ref, &entry.model)
        .with_instructions("Use echo.")
        .with_allowed_tools(["echo"]);
    let orchestrator = Orchestrator::builder(OrchestratorConfig::new(dir.path().join("store")))
        .agents(vec![agent])
        .gateway(Arc::new(build(entry)))
        .host_tools(vec![Arc::new(Echo)])
        .build()
        .await
        .unwrap();
    let who = CallerContext::new("owner", "owner");
    let sessions = orchestrator.sessions();
    let sid = sessions
        .create_with_policy(&who, "agent", Default::default())
        .await
        .unwrap();
    let turn = sessions.submit(&who, &sid, "hello").await.unwrap();
    let final_run = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let result = sessions.result(&who, &sid, &turn.turn_id).await.unwrap();
            if result.status != RunStatus::Running {
                break result;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(final_run.status, RunStatus::Completed, "{final_run:?}");
    assert_eq!(final_run.output.as_deref(), Some("done"));
    orchestrator.shutdown().await.unwrap();
}
