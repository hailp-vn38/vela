use super::*;

async fn add_account(hub: &LlmGatewayHub, code: &str) -> String {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: code.to_owned(),
            redirect_uri: None,
        })
        .await
        .unwrap();
    let url = Url::parse(challenge.authorize_url.as_deref().unwrap()).unwrap();
    let state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1;
    let (_, account) = hub.complete_oauth_by_state(&state, code).await.unwrap();
    account.account_key
}

#[tokio::test]
async fn upstream_models_need_an_active_account() {
    let (hub, _, _db) = test_hub_with_fakes().await;
    assert_eq!(
        hub.list_upstream_models(GatewayVendor::Anthropic).await,
        Err(GatewayError::PoolExhausted)
    );
}

#[tokio::test]
async fn upstream_models_refresh_a_rejected_token_once() {
    let (hub, drivers, _db) = test_hub_with_fakes().await;
    let fake = &drivers[&GatewayVendor::Anthropic];
    add_account(&hub, "one").await;
    fake.set_models_rejected_token("tok_anthropic_one");

    let models = hub
        .list_upstream_models(GatewayVendor::Anthropic)
        .await
        .unwrap();
    assert_eq!(models[0].model, "anthropic-upstream");
    assert_eq!(fake.refresh_call_count(), 1);
}

#[tokio::test]
async fn upstream_models_fall_back_to_the_next_account() {
    let (hub, drivers, _db) = test_hub_with_fakes().await;
    let fake = &drivers[&GatewayVendor::Anthropic];
    let first = add_account(&hub, "one").await;
    add_account(&hub, "two").await;
    hub.update_account(
        &first,
        UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(1),
        },
    )
    .await
    .unwrap();
    fake.set_models_rejected_token("tok_anthropic_one");
    fake.set_next_refresh_error(Some(GatewayError::AccountReauthRequired));

    let models = hub
        .list_upstream_models(GatewayVendor::Anthropic)
        .await
        .unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(fake.refresh_call_count(), 1);
}
