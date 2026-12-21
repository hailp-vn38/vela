use super::*;

#[test]
fn provider_health_local_runtime_states_map_to_ready_failed_or_not_loaded() {
    assert!(matches!(
        runtime_state_outcome(RuntimeState::Ready),
        ProbeOutcome::Success { .. }
    ));
    assert!(matches!(
        runtime_state_outcome(RuntimeState::Failed),
        ProbeOutcome::Failure {
            kind: HealthSignalKind::RuntimeFailed,
            ..
        }
    ));
    assert!(matches!(
        runtime_state_outcome(RuntimeState::Quarantined),
        ProbeOutcome::Failure {
            kind: HealthSignalKind::RuntimeFailed,
            ..
        }
    ));
    for state in [
        RuntimeState::Cold,
        RuntimeState::Queued,
        RuntimeState::Loading,
        RuntimeState::Draining,
    ] {
        assert!(matches!(
            runtime_state_outcome(state),
            ProbeOutcome::Failure {
                kind: HealthSignalKind::RuntimeNotLoaded,
                ..
            }
        ));
    }
}

#[test]
fn provider_health_gateway_lease_errors_map_to_health_reasons() {
    use llm_gateway::NoLease;
    assert_eq!(
        gateway_lease_failure(NoLease::CoolingDown {
            retry_after_secs: Some(30)
        }),
        HealthSignalKind::RateLimited
    );
    assert_eq!(
        gateway_lease_failure(NoLease::NeedsReauth),
        HealthSignalKind::Unauthorized
    );
    assert_eq!(
        gateway_lease_failure(NoLease::Unavailable),
        HealthSignalKind::Unreachable
    );
}

async fn test_database() -> Arc<Database> {
    Arc::new(
        Database::connect(&crate::config::DatabaseConfig {
            url: "sqlite::memory:".into(),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .unwrap(),
    )
}

/// A prober whose gateway hub reads the same database, with no accounts.
fn gateway_prober(database: Arc<Database>) -> ProductionProber {
    let cipher =
        Arc::new(crate::database::credentials::CredentialCipher::new(1, &[0x42; 32]).unwrap());
    let hub = llm_gateway::LlmGatewayHub::new(Some(database.pool().clone()), cipher.clone());
    ProductionProber::new(Some(database), cipher, None, hub.leases())
}

fn gateway_ref() -> ProviderRef {
    ProviderRef::parse("gateway:cc/claude-test", Some("llm")).unwrap()
}

async fn create_gateway_row(database: &Database, enabled: bool) {
    use llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings {
            enabled,
            ..GatewayModelSettings::new(
                ModelRef::parse("cc/claude-test").unwrap(),
                "Claude test".to_owned(),
            )
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn gateway_ref_without_a_row_has_no_configuration() {
    let database = test_database().await;
    let outcome = Prober::probe(&gateway_prober(database), &gateway_ref()).await;
    assert_eq!(
        outcome,
        ProbeOutcome::Unsupported {
            detail: Some("provider_configuration_unavailable".into()),
        }
    );
}

#[tokio::test]
async fn disabled_gateway_row_is_reported_as_disabled() {
    let database = test_database().await;
    create_gateway_row(&database, false).await;
    let outcome = Prober::probe(&gateway_prober(database), &gateway_ref()).await;
    assert_eq!(
        outcome,
        ProbeOutcome::Unsupported {
            detail: Some("provider_disabled".into()),
        }
    );
}

#[tokio::test]
async fn enabled_gateway_row_without_an_account_is_probed_from_leases() {
    let database = test_database().await;
    create_gateway_row(&database, true).await;
    let outcome = Prober::probe(&gateway_prober(database), &gateway_ref()).await;
    assert_eq!(
        outcome,
        ProbeOutcome::Failure {
            kind: HealthSignalKind::Unreachable,
            latency_ms: None,
            detail: None,
        }
    );
}

/// A prober over a gateway hub with one logged-in Anthropic account and an enabled Claude row.
async fn prober_with_an_active_account() -> ProductionProber {
    use llm_gateway::{
        GatewayModelSettings, GatewayModels, GatewayVendor, ModelRef, OAuthCallbackSubmission,
        StartOAuthLoginRequest,
    };
    let (hub, pool) = crate::providers::test_hub::create_test_hub_with_pool().await;
    GatewayModels::new(Some(pool))
        .create(GatewayModelSettings::new(
            ModelRef::parse("cc/claude-test").unwrap(),
            "Claude test".to_owned(),
        ))
        .await
        .unwrap();
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude test".to_owned(),
            redirect_uri: None,
        })
        .await
        .unwrap();
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "code".to_owned(),
            state: None,
        },
    )
    .await
    .unwrap();
    let cipher =
        Arc::new(crate::database::credentials::CredentialCipher::new(1, &[0x42; 32]).unwrap());
    ProductionProber::new(None, cipher, None, hub.leases())
}

#[tokio::test]
async fn enabled_gateway_row_with_an_active_account_is_available() {
    let outcome = Prober::probe(&prober_with_an_active_account().await, &gateway_ref()).await;
    assert_eq!(
        outcome,
        ProbeOutcome::Success {
            latency_ms: None,
            detail: Some("lease_available".into()),
        }
    );
}
