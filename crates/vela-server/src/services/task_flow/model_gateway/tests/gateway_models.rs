//! `gateway:<model ref>` agent routes. A ref sends the same upstream request as the legacy
//! `llm_gateway` line for the same model (G1), and a model the catalog does not serve never
//! reaches upstream (G5).

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use orchestrator::{GatewayError, ModelGateway};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher},
    providers::ProviderBuildContext,
    services::{
        llm_gateway::{
            FakeOAuthVendorDriver, GatewayBinding, GatewayModelSettings, GatewayModels,
            GatewayVendor, LlmGatewayHub, ModelRef, OAuthCallbackSubmission, OAuthVendorDriver,
            StartOAuthLoginRequest,
        },
        task_flow::agent_settings::ResolvedLlmProvider,
    },
};

use super::super::ServerModelGateway;
use super::{provider, request};

/// Each request the fake codex upstream received: sorted headers and the JSON body.
type Captured = Arc<Mutex<Vec<(Vec<(String, String)>, Value)>>>;

const CODEX_SSE: &str = concat!(
    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
    "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n\n",
);

/// Serves `/backend-api/codex/responses` and returns the codex base URL that reaches it.
async fn codex_upstream(captured: Captured) -> String {
    let app = Router::new()
        .route(
            "/backend-api/codex/responses",
            post(
                |State(captured): State<Captured>, headers: HeaderMap, body: Bytes| async move {
                    let mut headers: Vec<(String, String)> = headers
                        .iter()
                        .map(|(name, value)| {
                            (
                                name.as_str().to_owned(),
                                value.to_str().unwrap_or_default().to_owned(),
                            )
                        })
                        .collect();
                    headers.sort();
                    let body = serde_json::from_slice(&body).expect("upstream JSON body");
                    captured.lock().unwrap().push((headers, body));
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        CODEX_SSE,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(captured);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/backend-api/codex")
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

/// A hub with one logged-in codex account, backed by the fake vendor driver.
async fn codex_hub(database: &Database) -> Arc<LlmGatewayHub> {
    let vendor = GatewayVendor::OpenaiCodex;
    let driver = Arc::new(FakeOAuthVendorDriver::new(vendor));
    let drivers = BTreeMap::from([(vendor, driver as Arc<dyn OAuthVendorDriver>)]);
    let hub = Arc::new(LlmGatewayHub::with_drivers(
        Some(database.pool().clone()),
        Arc::new(CredentialCipher::new(1, &[0x42; 32]).unwrap()),
        drivers,
    ));
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor,
            label: "T06 codex".into(),
            redirect_uri: None,
        })
        .await
        .unwrap();
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "t06_code".into(),
            state: None,
        },
    )
    .await
    .unwrap();
    hub
}

/// The legacy line: an `llm_gateway` row bound to the codex pool.
fn legacy_entry(base_url: String) -> ResolvedLlmProvider {
    let mut entry = provider(base_url);
    entry.provider_ref = "legacy:codex".into();
    entry.adapter = "llm_gateway".into();
    entry.api_key = None;
    entry.model = "gpt-test".into();
    entry.gateway_binding = Some(GatewayBinding::Pool(GatewayVendor::OpenaiCodex));
    entry.max_tokens = 512;
    entry
}

/// The same model as a `gateway:` entry, as the catalog lists it.
fn gateway_entry(base_url: String, model_ref: &str) -> ResolvedLlmProvider {
    let model = ModelRef::parse(model_ref).unwrap();
    let mut entry = provider(base_url);
    entry.provider_ref = format!("gateway:{model}");
    entry.adapter = "gateway".into();
    entry.api_key = None;
    entry.model = model.model().to_owned();
    entry.gateway_binding = None;
    entry.gateway_model = Some(model);
    entry.max_tokens = 512;
    entry
}

#[tokio::test]
async fn g1_gateway_ref_sends_the_request_the_legacy_line_sends() {
    let database = test_database().await;
    let hub = codex_hub(&database).await;
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings {
            max_tokens: Some(512),
            ..GatewayModelSettings::new(
                ModelRef::parse("cx/gpt-test").unwrap(),
                "GPT test".to_owned(),
            )
        })
        .await
        .unwrap();
    let captured = Captured::default();
    let base_url = codex_upstream(Arc::clone(&captured)).await;
    let context = ProviderBuildContext::from_hub(&hub);
    let legacy = ServerModelGateway::new(&[legacy_entry(base_url.clone())], &context, None, None);
    let gateway = ServerModelGateway::new(
        &[gateway_entry(base_url, "cx/gpt-test")],
        &context,
        None,
        None,
    );
    let mut legacy_request = request();
    legacy_request.provider_id = "legacy:codex".into();
    legacy_request.model_id = "gpt-test".into();
    let mut gateway_request = request();
    gateway_request.provider_id = "gateway:cx/gpt-test".into();
    gateway_request.model_id = "gpt-test".into();

    legacy
        .complete(&legacy_request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap();
    gateway
        .complete(&gateway_request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap();

    let upstream = captured.lock().unwrap();
    assert_eq!(upstream.len(), 2, "both routes reach the upstream");
    assert_eq!(
        upstream[0], upstream[1],
        "the gateway ref sends the same request"
    );
    assert_eq!(upstream[1].1["model"], "gpt-test");
}

#[tokio::test]
async fn g5_gateway_ref_outside_the_catalog_is_unavailable_without_upstream() {
    let database = test_database().await;
    let hub = codex_hub(&database).await;
    let captured = Captured::default();
    let base_url = codex_upstream(Arc::clone(&captured)).await;
    // Listed as an entry, but no llm_gateway_models row serves it.
    let gateway = ServerModelGateway::new(
        &[gateway_entry(base_url, "cx/gone")],
        &ProviderBuildContext::from_hub(&hub),
        None,
        None,
    );
    let mut gone_request = request();
    gone_request.provider_id = "gateway:cx/gone".into();
    gone_request.model_id = "gone".into();

    let error = gateway
        .complete(&gone_request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();

    assert_eq!(error, GatewayError::NotConfigured);
    assert!(captured.lock().unwrap().is_empty());
}
