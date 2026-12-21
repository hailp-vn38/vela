//! Characterization tests for Gateway Call (G1-G5).
//!
//! This module is intentionally disabled until ticket 02 adds `run` and its public
//! result types. Keep the assertions intact and enable/adapt this module with that
//! implementation. The existing account seeding helper uses in-memory SQLite;
//! ticket 02 may replace it with the planned in-memory records fixture.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::{Barrier, Mutex as AsyncMutex};

fn failure(kind: FailureKind) -> AttemptFailure {
    AttemptFailure {
        kind,
        committed: false,
        detail: None,
    }
}

async fn login_account(hub: &LlmGatewayHub, vendor: GatewayVendor, label: &str) -> String {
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

#[tokio::test]
async fn gateway_call_c1_account_success_returns_lease_account_and_healthy_state() {
    let (hub, _, _) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c1").await;

    let result = hub
        .run(&GatewayBinding::Account(account_key.clone()), |_| async {
            Ok::<_, AttemptFailure>("ok")
        })
        .await
        .expect("call succeeds");

    assert_eq!(result.value, "ok");
    assert_eq!(result.account_key, account_key);
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(account_key)),
        Ok(())
    );
}

#[tokio::test]
async fn gateway_call_c2_unauthorized_refreshes_once_and_retries_with_new_token() {
    let (hub, fakes, _) = test_hub_with_fakes().await;
    let fake = fakes.get(&GatewayVendor::OpenaiCodex).expect("codex");
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c2").await;
    let calls = AtomicUsize::new(0);
    let tokens = Arc::new(AsyncMutex::new(Vec::new()));

    let result = hub
        .run(&GatewayBinding::Account(account_key), |lease| {
            let call = calls.fetch_add(1, Ordering::SeqCst);
            let tokens = Arc::clone(&tokens);
            async move {
                tokens
                    .lock()
                    .await
                    .push(lease.access_token.expose().to_owned());
                if call == 0 {
                    Err(failure(FailureKind::Unauthorized))
                } else {
                    Ok("refreshed")
                }
            }
        })
        .await
        .expect("refresh makes call succeed");

    let tokens = tokens.lock().await;
    assert_eq!(result.value, "refreshed");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(fake.refresh_call_count(), 1);
    assert_ne!(tokens[0], tokens[1], "retry uses refreshed token");
}

#[tokio::test]
async fn gateway_call_c3_second_unauthorized_requires_reauth_without_second_refresh() {
    let (hub, fakes, _) = test_hub_with_fakes().await;
    let fake = fakes.get(&GatewayVendor::OpenaiCodex).expect("codex");
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c3").await;

    let error = hub
        .run(&GatewayBinding::Account(account_key.clone()), |_| async {
            Err::<(), _>(failure(FailureKind::Unauthorized))
        })
        .await
        .expect_err("unauthorized after refresh");

    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Unauthorized)
    );
    assert_eq!(error.account_key.as_deref(), Some(account_key.as_str()));
    assert_eq!(fake.refresh_call_count(), 1);
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(account_key)),
        Err(GatewayError::AccountReauthRequired)
    );
}

#[tokio::test]
async fn gateway_call_c4_committed_unauthorized_is_not_refreshed() {
    let (hub, fakes, _) = test_hub_with_fakes().await;
    let fake = fakes.get(&GatewayVendor::OpenaiCodex).expect("codex");
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c4").await;
    let mut committed = failure(FailureKind::Unauthorized);
    committed.committed = true;

    let error = hub
        .run(&GatewayBinding::Account(account_key), |_| async {
            Err::<(), _>(committed.clone())
        })
        .await
        .expect_err("committed unauthorized is terminal");

    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Unauthorized)
    );
    assert_eq!(fake.refresh_call_count(), 0);
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(
            error.account_key.expect("attempt account key"),
        )),
        Err(GatewayError::AccountReauthRequired)
    );
}

#[tokio::test]
async fn gateway_call_run_pinned_bypasses_cooldown_and_reports_committed_unauthorized() {
    let (hub, fakes, _) = test_hub_with_fakes().await;
    let fake = fakes.get(&GatewayVendor::OpenaiCodex).expect("codex");
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "pinned-auth").await;
    let mut rate_limited = failure(FailureKind::RateLimited {
        retry_after_secs: Some(30),
    });
    rate_limited.committed = true;

    hub.run(&GatewayBinding::Account(account_key.clone()), |_| async {
        Err::<(), _>(rate_limited.clone())
    })
    .await
    .expect_err("first durable attempt cools down the account");
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(account_key.clone())),
        Err(GatewayError::AccountCoolingDown)
    );

    let mut unauthorized = failure(FailureKind::Unauthorized);
    unauthorized.committed = true;
    let error = hub
        .leases()
        .run_pinned(&account_key, |_| async {
            Err::<(), _>(unauthorized.clone())
        })
        .await
        .expect_err("committed durable auth failure is terminal");

    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Unauthorized)
    );
    assert_eq!(fake.refresh_call_count(), 0);
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(account_key)),
        Err(GatewayError::AccountReauthRequired)
    );
}

#[tokio::test]
async fn gateway_call_c5_rate_limited_account_cools_down_and_pool_fails_over_to_another() {
    let (hub, _, _) = test_hub_with_fakes().await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c5-a").await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c5-b").await;
    let binding = GatewayBinding::Pool(GatewayVendor::OpenaiCodex);
    let attempted = Arc::new(AsyncMutex::new(Vec::new()));

    let result = hub
        .run(&binding, |lease| {
            let attempted = Arc::clone(&attempted);
            async move {
                let key = lease.account_key.clone();
                let mut keys = attempted.lock().await;
                keys.push(key.clone());
                if keys.len() == 1 {
                    Err(AttemptFailure {
                        kind: FailureKind::RateLimited {
                            retry_after_secs: Some(30),
                        },
                        committed: false,
                        detail: None,
                    })
                } else {
                    Ok(key)
                }
            }
        })
        .await
        .expect("pool fails over");

    let attempted = attempted.lock().await;
    assert_eq!(attempted.len(), 2);
    assert_ne!(attempted[0], attempted[1]);
    assert_eq!(result.account_key, attempted[1]);
    assert_eq!(result.value, attempted[1]);
    assert_eq!(
        hub.health_probe(&GatewayBinding::Account(attempted[0].clone())),
        Err(GatewayError::AccountCoolingDown)
    );
}

#[tokio::test]
async fn gateway_call_c6_pool_with_no_other_ready_account_returns_last_transient_failure() {
    let (hub, _, _) = test_hub_with_fakes().await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c6-a").await;
    let attempts = AtomicUsize::new(0);

    let error = hub
        .run(
            &GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
            |_| async {
                attempts.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(failure(FailureKind::Transient))
            },
        )
        .await
        .expect_err("transient failure is retained");

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Transient)
    );
}

#[tokio::test]
async fn gateway_call_c7_pool_attempts_are_bounded_by_max_failover_attempts() {
    let (hub, _, _) = test_hub_with_fakes().await;
    for n in 0..5 {
        login_account(&hub, GatewayVendor::OpenaiCodex, &format!("c7-{n}")).await;
    }
    let attempted = Arc::new(AsyncMutex::new(Vec::new()));

    let error = hub
        .run(&GatewayBinding::Pool(GatewayVendor::OpenaiCodex), |lease| {
            let attempted = Arc::clone(&attempted);
            async move {
                attempted.lock().await.push(lease.account_key);
                Err::<(), _>(failure(FailureKind::Transient))
            }
        })
        .await
        .expect_err("pool attempt limit reached");

    let attempted = attempted.lock().await;
    assert_eq!(attempted.len(), 4);
    assert_eq!(
        attempted
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        4
    );
    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Transient)
    );
}

#[tokio::test]
async fn gateway_call_c8_committed_transient_failure_does_not_fail_over() {
    let (hub, _, _) = test_hub_with_fakes().await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c8-a").await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c8-b").await;
    let attempts = AtomicUsize::new(0);
    let mut committed = failure(FailureKind::Transient);
    committed.committed = true;

    let error = hub
        .run(&GatewayBinding::Pool(GatewayVendor::OpenaiCodex), |_| {
            attempts.fetch_add(1, Ordering::SeqCst);
            let committed = committed.clone();
            async move { Err::<(), _>(committed) }
        })
        .await
        .expect_err("committed attempt is terminal");

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Transient)
    );
}

#[tokio::test]
async fn gateway_call_c9_fatal_failure_does_not_fail_over() {
    let (hub, _, _) = test_hub_with_fakes().await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c9-a").await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c9-b").await;
    let attempts = AtomicUsize::new(0);

    let error = hub
        .run(
            &GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
            |_| async {
                attempts.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(failure(FailureKind::Fatal))
            },
        )
        .await
        .expect_err("fatal failure is terminal");

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Fatal)
    );
}

#[tokio::test]
async fn gateway_call_c10_empty_ready_pool_returns_cooling_down_without_calling_attempt() {
    let (hub, _, _) = test_hub_with_fakes().await;
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c10").await;
    hub.run(&GatewayBinding::Account(account_key), |_| async {
        Err::<(), _>(AttemptFailure {
            kind: FailureKind::RateLimited {
                retry_after_secs: Some(30),
            },
            committed: false,
            detail: None,
        })
    })
    .await
    .expect_err("seed cooldown");
    let attempts = AtomicUsize::new(0);

    let error = hub
        .run(
            &GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
            |_| async {
                attempts.fetch_add(1, Ordering::SeqCst);
                Ok::<_, AttemptFailure>(())
            },
        )
        .await
        .expect_err("no ready lease");

    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    // The cooldown was seeded for 30 s, so the remaining time is 29 or 30 whole seconds.
    assert!(
        matches!(
            error.kind,
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
                retry_after_secs: Some(29..=30)
            })
        ),
        "unexpected kind: {:?}",
        error.kind
    );
}

#[tokio::test]
async fn gateway_call_cooling_down_pool_reports_the_shortest_remaining_cooldown() {
    let (hub, _, _) = test_hub_with_fakes().await;
    let long = login_account(&hub, GatewayVendor::OpenaiCodex, "cooling-long").await;
    let short = login_account(&hub, GatewayVendor::OpenaiCodex, "cooling-short").await;
    for (account_key, secs) in [(&long, 120), (&short, 40)] {
        hub.run(&GatewayBinding::Account(account_key.clone()), |_| async {
            Err::<(), _>(failure(FailureKind::RateLimited {
                retry_after_secs: Some(secs),
            }))
        })
        .await
        .expect_err("seed cooldown");
    }

    let error = hub
        .run(
            &GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
            |_| async { Ok::<_, AttemptFailure>(()) },
        )
        .await
        .expect_err("no ready lease");

    assert!(
        matches!(
            error.kind,
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
                retry_after_secs: Some(39..=40)
            })
        ),
        "unexpected kind: {:?}",
        error.kind
    );
}

#[test]
fn a_cooling_down_lease_reaches_the_llm_error_with_its_retry_time() {
    let error = crate::GatewayCallError {
        kind: GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
            retry_after_secs: Some(12),
        }),
        account_key: None,
        detail: None,
    };

    assert_eq!(
        llm_types::LlmError::from(error),
        llm_types::LlmError::RateLimited {
            retry_after_secs: Some(12)
        }
    );
}

#[tokio::test]
async fn gateway_call_c11_concurrent_unauthorized_calls_share_one_refresh() {
    let (hub, fakes, _) = test_hub_with_fakes().await;
    let fake = fakes.get(&GatewayVendor::OpenaiCodex).expect("codex");
    let account_key = login_account(&hub, GatewayVendor::OpenaiCodex, "c11").await;
    let binding = GatewayBinding::Account(account_key);
    let first_attempts = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(2));

    let mut calls = Vec::new();
    for _ in 0..2 {
        let hub = Arc::clone(&hub);
        let binding = binding.clone();
        let first_attempts = Arc::clone(&first_attempts);
        let barrier = Arc::clone(&barrier);
        calls.push(tokio::spawn(async move {
            hub.run(&binding, |_| {
                let first_attempts = Arc::clone(&first_attempts);
                let barrier = Arc::clone(&barrier);
                async move {
                    if first_attempts.fetch_add(1, Ordering::SeqCst) < 2 {
                        barrier.wait().await;
                        Err(failure(FailureKind::Unauthorized))
                    } else {
                        Ok(())
                    }
                }
            })
            .await
        }));
    }
    for call in calls {
        call.await.expect("task joins").expect("refresh succeeds");
    }

    assert_eq!(first_attempts.load(Ordering::SeqCst), 4);
    assert_eq!(fake.refresh_call_count(), 1);
}

#[tokio::test]
async fn gateway_call_c12_final_attempt_error_keeps_detail_and_account_key() {
    let (hub, _, _) = test_hub_with_fakes().await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c12-a").await;
    login_account(&hub, GatewayVendor::OpenaiCodex, "c12-b").await;
    let last = Arc::new(AsyncMutex::new(None));

    let error = hub
        .run(&GatewayBinding::Pool(GatewayVendor::OpenaiCodex), |lease| {
            let last = Arc::clone(&last);
            async move {
                *last.lock().await = Some(lease.account_key);
                Err::<(), _>(AttemptFailure {
                    kind: FailureKind::Rejected,
                    committed: false,
                    detail: Some("x".to_owned()),
                })
            }
        })
        .await
        .expect_err("pool exhausted on rejected requests");

    assert_eq!(
        error.kind,
        GatewayCallErrorKind::Attempt(FailureKind::Rejected)
    );
    assert_eq!(error.detail.as_deref(), Some("x"));
    assert_eq!(error.account_key, *last.lock().await);
}
