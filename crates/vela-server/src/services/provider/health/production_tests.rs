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
fn provider_health_gateway_pool_errors_map_without_network_or_account_details() {
    use crate::services::llm_gateway::GatewayError;
    assert_eq!(
        gateway_failure_kind(&GatewayError::AccountReauthRequired),
        HealthSignalKind::Unauthorized
    );
    assert_eq!(
        gateway_failure_kind(&GatewayError::AccountCoolingDown),
        HealthSignalKind::RateLimited
    );
    assert_eq!(
        gateway_failure_kind(&GatewayError::PoolExhausted),
        HealthSignalKind::UpstreamError
    );
}
