use super::*;
use crate::providers::config_catalog::ProviderOrigin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

struct FakeClock(AtomicU64);
impl Clock for FakeClock {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(self.0.fetch_add(1, Ordering::SeqCst))
    }
}

struct FakeProber {
    outcome: Mutex<ProbeOutcome>,
    calls: AtomicUsize,
    gate: Option<Arc<tokio::sync::Notify>>,
}

impl FakeProber {
    fn new(outcome: ProbeOutcome) -> Self {
        Self {
            outcome: Mutex::new(outcome),
            calls: AtomicUsize::new(0),
            gate: None,
        }
    }

    fn gated() -> Self {
        Self {
            outcome: Mutex::new(ProbeOutcome::Success {
                latency_ms: Some(7),
                detail: None,
            }),
            calls: AtomicUsize::new(0),
            gate: Some(Arc::new(tokio::sync::Notify::new())),
        }
    }
}

impl Prober for FakeProber {
    fn probe<'a>(
        &'a self,
        _provider: &'a ProviderRef,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + 'a>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            self.outcome.lock().unwrap().clone()
        })
    }
}

fn provider(key: &str) -> ProviderRef {
    ProviderRef {
        origin: ProviderOrigin::Config,
        kind: "llm".into(),
        key: key.into(),
    }
}

fn health(prober: Arc<dyn Prober>) -> ProviderHealth {
    ProviderHealth::with_clock_and_timeout(
        prober,
        Arc::new(FakeClock(AtomicU64::new(1_000))),
        Duration::from_secs(2),
    )
}

#[tokio::test]
async fn health_observations_follow_the_transition_table_and_ignore_request_errors() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let provider = provider("primary");

    service.observe(&provider, HealthSignal::success(Some(14)));
    let up = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(up.status, HealthStatus::Up);
    assert_eq!(up.reason, HealthReason::Ok);
    assert_eq!(up.source, HealthSource::Traffic);

    service.observe(
        &provider,
        HealthSignal::failure(HealthSignalKind::Unreachable, None),
    );
    let first_failure = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(first_failure.status, HealthStatus::Degraded);
    assert_eq!(first_failure.consecutive_failures, 1);

    service.observe(
        &provider,
        HealthSignal::failure(HealthSignalKind::Timeout, None),
    );
    let second_failure = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(second_failure.status, HealthStatus::Down);
    assert_eq!(second_failure.consecutive_failures, 2);

    service.observe(
        &provider,
        HealthSignal::failure(HealthSignalKind::RateLimited, None),
    );
    assert_eq!(
        service
            .current_entry(&provider.public_key())
            .unwrap()
            .status,
        HealthStatus::Degraded
    );
    service.observe(
        &provider,
        HealthSignal::failure(HealthSignalKind::Unauthorized, None),
    );
    let unauthorized = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(unauthorized.status, HealthStatus::Down);
    assert_eq!(unauthorized.reason, HealthReason::Unauthorized);

    service.observe(&provider, HealthSignal::success(Some(3)));
    let recovered = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(recovered.status, HealthStatus::Up);
    assert_eq!(recovered.consecutive_failures, 0);

    service.observe(
        &provider,
        HealthSignal::failure(HealthSignalKind::UpstreamError, None),
    );
    let upstream_failure = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(upstream_failure.status, HealthStatus::Degraded);
    assert_eq!(upstream_failure.reason, HealthReason::UpstreamError);

    let checked_at = upstream_failure.checked_at;
    for ignored in [
        HealthSignalKind::Rejected,
        HealthSignalKind::UnsupportedCapability,
        HealthSignalKind::ToolOutcomeUnknown,
        HealthSignalKind::Cancelled,
    ] {
        service.observe(
            &provider,
            HealthSignal::failure(ignored, Some("ignored request outcome".into())),
        );
        assert_eq!(
            service
                .current_entry(&provider.public_key())
                .unwrap()
                .checked_at,
            checked_at
        );
    }
}

#[tokio::test]
async fn health_catalog_sync_adds_unknown_removes_missing_and_marks_disabled() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let active = provider("active");
    let disabled = provider("disabled");
    service.sync_catalog(vec![(active.clone(), true), (disabled.clone(), false)]);

    let snapshot = service.snapshot().borrow().clone();
    assert_eq!(
        snapshot.entries[&active.public_key()].status,
        HealthStatus::Unknown
    );
    let disabled_entry = &snapshot.entries[&disabled.public_key()];
    assert_eq!(disabled_entry.status, HealthStatus::Unknown);
    assert_eq!(disabled_entry.reason, HealthReason::Disabled);

    service.sync_catalog(vec![(active.clone(), true)]);
    let snapshot = service.snapshot().borrow().clone();
    assert!(snapshot.entries.contains_key(&active.public_key()));
    assert!(!snapshot.entries.contains_key(&disabled.public_key()));
}

#[tokio::test]
async fn provider_health_sync_catalog_noop_does_not_publish_a_new_snapshot() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let mut subscriber = service.snapshot();

    service.sync_catalog(Vec::new());

    assert!(
        tokio::time::timeout(Duration::from_millis(20), subscriber.changed())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn health_concurrent_manual_checks_share_one_probe_and_publish_the_latest_snapshot() {
    let prober = Arc::new(FakeProber::gated());
    let service = health(prober.clone());
    let provider = provider("primary");
    let mut subscriber = service.snapshot();
    let first_service = service.clone();
    let first_provider = provider.clone();
    let first = tokio::spawn(async move { first_service.check_now(&first_provider).await });
    while prober.calls.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    let second_service = service.clone();
    let second_provider = provider.clone();
    let second = tokio::spawn(async move { second_service.check_now(&second_provider).await });
    tokio::task::yield_now().await;
    assert_eq!(prober.calls.load(Ordering::SeqCst), 1);
    prober.gate.as_ref().unwrap().notify_one();
    let first = first.await.unwrap();
    let second = second.await.unwrap();
    assert_eq!(first, second);
    assert_eq!(first.status, HealthStatus::Up);

    subscriber.changed().await.unwrap();
    let snapshot = subscriber.borrow().clone();
    assert_eq!(snapshot.entries[&provider.public_key()], first);
}

#[tokio::test]
async fn health_manual_probe_timeout_is_reported_as_timeout() {
    let prober = Arc::new(FakeProber::gated());
    let service = ProviderHealth::with_clock_and_timeout(
        prober,
        Arc::new(FakeClock(AtomicU64::new(1_000))),
        Duration::from_millis(10),
    );
    let entry = service.check_now(&provider("slow")).await;
    assert_eq!(entry.status, HealthStatus::Degraded);
    assert_eq!(entry.reason, HealthReason::Timeout);
}

#[tokio::test]
async fn health_disabled_provider_is_not_probed() {
    let prober = Arc::new(FakeProber::new(ProbeOutcome::Success {
        latency_ms: None,
        detail: None,
    }));
    let service = health(prober.clone());
    let provider = provider("disabled");
    service.sync_catalog(vec![(provider.clone(), false)]);
    let entry = service.check_now(&provider).await;
    assert_eq!(entry.reason, HealthReason::Disabled);
    assert_eq!(prober.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn serialized_health_redacts_secrets_and_bounds_detail() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let provider = provider("primary");
    service.observe(
        &provider,
        HealthSignal::failure(
            HealthSignalKind::UpstreamError,
            Some("Bearer topsecret https://example.test/path?access_token=hidden".to_owned()),
        ),
    );
    let snapshot = service.snapshot().borrow().clone();
    let json = serde_json::to_string(&snapshot).unwrap();
    assert!(!json.contains("topsecret"));
    assert!(!json.contains("example.test"));
    assert!(!json.contains("hidden"));
    assert!(
        snapshot.entries[&provider.public_key()]
            .detail
            .as_ref()
            .unwrap()
            .len()
            <= 200
    );
}

#[tokio::test]
async fn unsupported_probe_keeps_traffic_derived_status() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let provider = provider("primary");
    service.observe(&provider, HealthSignal::success(Some(5)));
    let entry = service.probe(&provider, Duration::from_secs(1)).await;
    assert_eq!(entry.status, HealthStatus::Up);
    assert_eq!(entry.source, HealthSource::Traffic);
}

#[tokio::test]
async fn rate_limiting_does_not_escalate_a_following_timeout_to_down() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let provider = provider("primary");
    service.observe(&provider, HealthSignal::failure(HealthSignalKind::RateLimited, None));
    service.observe(&provider, HealthSignal::failure(HealthSignalKind::Timeout, None));
    let entry = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(entry.status, HealthStatus::Degraded);
}

#[tokio::test]
async fn traffic_does_not_overwrite_disabled() {
    let service = health(Arc::new(FakeProber::new(ProbeOutcome::Unsupported {
        detail: None,
    })));
    let provider = provider("primary");
    service.sync_catalog(vec![(provider.clone(), false)]);
    service.observe(&provider, HealthSignal::success(None));
    let entry = service.current_entry(&provider.public_key()).unwrap();
    assert_eq!(entry.reason, HealthReason::Disabled);
}

struct PanickingProber;
impl Prober for PanickingProber {
    fn probe<'a>(
        &'a self,
        _provider: &'a ProviderRef,
    ) -> Pin<Box<dyn Future<Output = ProbeOutcome> + Send + 'a>> {
        Box::pin(async { panic!("probe panic") })
    }
}

#[tokio::test]
async fn panicking_probe_releases_the_single_flight_slot() {
    let service = health(Arc::new(PanickingProber));
    let provider = provider("primary");
    let _ = service.check_now(&provider).await;
    tokio::task::yield_now().await;
    assert!(service.0.in_flight.lock().unwrap().is_empty());
}

#[test]
fn sanitize_detail_redacts_every_bearer_token() {
    let text = sanitize_detail(Some("Bearer aaa failed then bearer bbb".into())).unwrap();
    assert!(!text.contains("aaa") && !text.contains("bbb"));
}
