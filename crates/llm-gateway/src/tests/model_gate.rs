//! G5: a model ref that the catalog does not serve is refused before any account is leased.

use std::time::Duration;

use llm_types::{LlmError, LlmRequest};

use super::test_hub_with_fakes;
use crate::{
    CallMode, FailureKind, Gateway, GatewayCallError, GatewayCallErrorKind, GatewayModel,
    GatewayModelSettings, GatewayModels, GatewayVendor, ModelRef, OAuthCallbackSubmission,
    StartOAuthLoginRequest, gateway::CallOptions,
};

async fn login_account(hub: &crate::LlmGatewayHub, vendor: GatewayVendor, label: &str) -> String {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor,
            label: label.to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start login");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: label.to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete login")
    .account_key
}

/// Refused before any account was leased, so the call never reached an upstream.
fn assert_refused_before_lease(error: &GatewayCallError) {
    assert_eq!(error.kind, GatewayCallErrorKind::Refused, "{error:?}");
    assert_eq!(error.account_key, None, "{error:?}");
    assert_eq!(error.detail, None, "{error:?}");
    assert_eq!(LlmError::from(error.clone()), LlmError::Rejected);
}

fn settings(model_ref: &str) -> GatewayModelSettings {
    GatewayModelSettings::new(
        ModelRef::parse(model_ref).expect("model ref"),
        "Display".to_owned(),
    )
}

#[tokio::test]
async fn g5_unknown_model_is_rejected_without_upstream_call() {
    let (hub, _, _) = test_hub_with_fakes().await;
    let gateway = Gateway::new(hub.leases(), Duration::from_secs(30)).expect("gateway");
    let model = ModelRef::parse("cx/gpt-not-in-catalog").expect("model ref");
    let request = LlmRequest::text_turn("hi".to_owned());

    let error = gateway
        .open_chat(&model, &request, CallMode::default())
        .await
        .expect_err("unknown model is refused");

    assert_refused_before_lease(&error);
}

#[tokio::test]
async fn g5_disabled_model_is_rejected_without_upstream_call() {
    let (hub, _, db) = test_hub_with_fakes().await;
    let models = GatewayModels::new(Some(db));
    let mut disabled = settings("cx/gpt-6-luna");
    disabled.enabled = false;
    models.create(disabled).await.expect("catalog row");
    let gateway = Gateway::new(hub.leases(), Duration::from_secs(30)).expect("gateway");
    let model = ModelRef::parse("cx/gpt-6-luna").expect("model ref");

    let error = gateway
        .open_chat(
            &model,
            &LlmRequest::text_turn("hi".to_owned()),
            CallMode::default(),
        )
        .await
        .expect_err("disabled model is refused");

    assert_refused_before_lease(&error);
}

#[tokio::test]
async fn g5_account_vendor_mismatch_is_rejected() {
    let (hub, _, db) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, GatewayVendor::Anthropic, "g5claude").await;
    GatewayModels::new(Some(db))
        .create(settings("cx/gpt-6-luna"))
        .await
        .expect("catalog row");
    let gateway = Gateway::new(hub.leases(), Duration::from_secs(30)).expect("gateway");
    let model = ModelRef::parse(&format!("cx/gpt-6-luna@{account_key}")).expect("pinned ref");

    let error = gateway
        .open_chat(
            &model,
            &LlmRequest::text_turn("hi".to_owned()),
            CallMode::default(),
        )
        .await
        .expect_err("account of another vendor is refused");

    // The vendor check is not a catalog refusal, so it keeps the rejected-call kind.
    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Rejected),
        "{error:?}"
    );
    assert_eq!(error.account_key, None, "{error:?}");
    assert_eq!(LlmError::from(error), LlmError::Rejected);
}

#[test]
fn model_row_supplies_call_options() {
    let mut settings = settings("gm/gemini-3-pro");
    settings.max_tokens = Some(8192);
    settings.temperature_percent = Some(70);
    settings.reasoning_effort = Some("high".to_owned());
    let row = GatewayModel {
        id: 1,
        settings,
        created_at: 0,
        updated_at: 0,
    };

    let options = CallOptions::from_model(&row, None, CallMode::default());

    assert_eq!(options.bound_vendor, GatewayVendor::Gemini);
    assert_eq!(options.model, "gemini-3-pro");
    assert_eq!(options.base_url, None);
    assert_eq!(options.max_tokens, Some(8192));
    assert_eq!(options.temperature_percent, Some(70));
    assert_eq!(options.reasoning_effort.as_deref(), Some("high"));
    assert!(!options.strict_completion);
}
