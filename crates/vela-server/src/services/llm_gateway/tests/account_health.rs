use super::*;

async fn login_account(hub: &LlmGatewayHub, label: &str) -> String {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: label.to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start OAuth login");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: label.to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete OAuth login")
    .account_key
}

async fn observe_unauthorized_without_refresh(
    hub: &LlmGatewayHub,
    db: &Database,
    account_key: &str,
) {
    use crate::database::credentials::CredentialCipher;

    let credential = crate::services::llm_gateway::types::OAuthTokenBundle {
        access_token: "account-without-refresh-token".to_owned(),
        refresh_token: None,
        upstream_oauth_token: None,
        account_context_id: None,
    };
    let cipher = CredentialCipher::new(1, &[0x42; 32]).expect("credential cipher");
    let credential_json = credential
        .seal(&cipher, account_key)
        .expect("seal non-refreshable credential");
    sqlx::query(
        "UPDATE llm_gateway_accounts SET credential_json = ?, status = 'active', last_error = NULL \
         WHERE account_key = ?",
    )
    .bind(credential_json)
    .bind(account_key)
    .execute(db.pool())
    .await
    .expect("update account credential");
    hub.reload_snapshot().await.expect("reload credential");

    let result = hub
        .run(
            &GatewayBinding::Account(account_key.to_owned()),
            |_| async {
                Err::<(), _>(AttemptFailure {
                    kind: FailureKind::Unauthorized,
                    committed: false,
                    detail: None,
                })
            },
        )
        .await;
    assert!(matches!(
        result,
        Err(crate::services::llm_gateway::GatewayCallError {
            kind: GatewayCallErrorKind::Attempt(FailureKind::Unauthorized),
            ..
        })
    ));
}

#[tokio::test]
async fn observed_unauthorized_survives_record_reload() {
    let (hub, _, db) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, "health-reload-401").await;

    observe_unauthorized_without_refresh(&hub, &db, &account_key).await;
    assert_eq!(
        hub.acquire_lease(&GatewayBinding::Account(account_key.clone()))
            .unwrap_err(),
        GatewayError::AccountReauthRequired
    );

    hub.reload_snapshot().await.expect("reload records");
    assert_eq!(
        hub.acquire_lease(&GatewayBinding::Account(account_key))
            .unwrap_err(),
        GatewayError::AccountReauthRequired
    );
}

#[tokio::test]
async fn changed_credential_clears_observed_unauthorized_on_reload() {
    use crate::database::credentials::CredentialCipher;

    let (hub, _, db) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, "health-reload-new-token").await;
    observe_unauthorized_without_refresh(&hub, &db, &account_key).await;

    let replacement = crate::services::llm_gateway::types::OAuthTokenBundle {
        access_token: "externally-rotated-access-token".to_owned(),
        refresh_token: Some("externally-rotated-refresh-token".to_owned()),
        upstream_oauth_token: None,
        account_context_id: None,
    };
    let cipher = CredentialCipher::new(1, &[0x42; 32]).expect("credential cipher");
    let credential_json = replacement
        .seal(&cipher, &account_key)
        .expect("seal replacement credentials");
    sqlx::query(
        "UPDATE llm_gateway_accounts SET credential_json = ?, status = 'active', last_error = NULL \
         WHERE account_key = ?",
    )
    .bind(credential_json)
    .bind(&account_key)
    .execute(db.pool())
    .await
    .expect("replace credential in records store");

    hub.reload_snapshot().await.expect("reload changed records");
    let lease = hub
        .acquire_lease(&GatewayBinding::Account(account_key.clone()))
        .expect("different credential clears the old 401 observation");
    assert_eq!(lease.account_key, account_key);
    assert_eq!(
        lease.access_token.expose(),
        "externally-rotated-access-token"
    );
}

#[tokio::test]
async fn cooldown_survives_record_reload() {
    let (hub, _, _) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, "health-reload-cooldown").await;

    hub.report_outcome(
        &account_key,
        GatewayCallOutcome::RateLimited {
            retry_after_secs: Some(30),
        },
    );
    assert_eq!(
        hub.acquire_lease(&GatewayBinding::Account(account_key.clone()))
            .unwrap_err(),
        GatewayError::AccountCoolingDown
    );

    hub.reload_snapshot().await.expect("reload records");
    assert_eq!(
        hub.acquire_lease(&GatewayBinding::Account(account_key.clone()))
            .unwrap_err(),
        GatewayError::AccountCoolingDown
    );
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(account_key)),
        Err(GatewayError::AccountCoolingDown)
    );
}
