use super::{
    DevicePresence, DevicePresenceSignal, DevicePresenceState, InMemoryPresenceStore,
    PresenceClock, StoredDevicePresence,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

struct ManualClock(AtomicI64);

impl ManualClock {
    fn new(now_ms: i64) -> Self {
        Self(AtomicI64::new(now_ms))
    }

    fn advance(&self, duration: Duration) {
        self.0
            .fetch_add(duration.as_millis() as i64, Ordering::SeqCst);
    }
}

impl PresenceClock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn registered_session_reports_in_session_until_its_matching_close() {
    let clock = Arc::new(ManualClock::new(1_000));
    let presence = DevicePresence::new(
        Arc::new(InMemoryPresenceStore::default()),
        clock.clone(),
        Duration::from_secs(60),
    );

    presence
        .record(
            7,
            DevicePresenceSignal::SessionOpened {
                session_id: "session-a".to_owned(),
            },
        )
        .await;
    assert_eq!(
        presence.get_many(&[7]).await[&7].state,
        DevicePresenceState::InSession
    );

    clock.advance(Duration::from_secs(1));
    presence
        .record(
            7,
            DevicePresenceSignal::SessionClosed {
                session_id: "session-a".to_owned(),
            },
        )
        .await;
    let snapshot = &presence.get_many(&[7]).await[&7];
    assert_eq!(snapshot.state, DevicePresenceState::Unknown);
    assert_eq!(snapshot.last_seen_at, Some(2_000));
}

#[tokio::test]
async fn replaced_session_cleanup_does_not_close_the_current_session() {
    let clock = Arc::new(ManualClock::new(10_000));
    let presence = DevicePresence::new(
        Arc::new(InMemoryPresenceStore::default()),
        clock.clone(),
        Duration::from_secs(60),
    );
    presence
        .record(
            7,
            DevicePresenceSignal::SessionOpened {
                session_id: "old".to_owned(),
            },
        )
        .await;
    clock.advance(Duration::from_secs(1));
    presence
        .record(
            7,
            DevicePresenceSignal::SessionOpened {
                session_id: "new".to_owned(),
            },
        )
        .await;
    clock.advance(Duration::from_secs(1));
    presence
        .record(
            7,
            DevicePresenceSignal::SessionClosed {
                session_id: "old".to_owned(),
            },
        )
        .await;

    let snapshot = &presence.get_many(&[7]).await[&7];
    assert_eq!(snapshot.state, DevicePresenceState::InSession);
    assert_eq!(snapshot.last_seen_at, Some(11_000));
}

#[tokio::test]
async fn beat_is_reachable_for_one_liveness_window_then_offline() {
    let clock = Arc::new(ManualClock::new(1_000));
    let presence = DevicePresence::new(
        Arc::new(InMemoryPresenceStore::default()),
        clock.clone(),
        Duration::from_secs(60),
    );
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(150));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Reachable
    );

    clock.advance(Duration::from_secs(151));
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Offline
    );
}

#[tokio::test]
async fn disconnecting_the_source_immediately_makes_a_recently_seen_device_unknown() {
    let clock = Arc::new(ManualClock::new(10_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    store.seed(
        12,
        StoredDevicePresence {
            kind: "physical".to_owned(),
            last_seen_at: Some(9_000),
            last_beat_at: Some(9_000),
        },
    );
    let presence = DevicePresence::new(store, clock.clone(), Duration::from_secs(60));
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(150));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Reachable
    );

    presence.source_connected(false).await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Unknown
    );
}

#[tokio::test]
async fn broker_recovery_grace_keeps_a_previously_seen_device_unknown() {
    let clock = Arc::new(ManualClock::new(50_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    store.seed(
        12,
        StoredDevicePresence {
            kind: "physical".to_owned(),
            last_seen_at: Some(1_000),
            last_beat_at: Some(1_000),
        },
    );
    let presence = DevicePresence::new(store, clock.clone(), Duration::from_secs(60));
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Unknown
    );
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(149));
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Unknown
    );
    clock.advance(Duration::from_secs(1));
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Offline
    );
}

#[tokio::test]
async fn paused_extends_reachability_but_does_not_create_offline_history() {
    let clock = Arc::new(ManualClock::new(10_000));
    let presence = DevicePresence::new(
        Arc::new(InMemoryPresenceStore::default()),
        clock.clone(),
        Duration::from_secs(60),
    );
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(150));
    presence.record(12, DevicePresenceSignal::Paused).await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Reachable
    );

    clock.advance(Duration::from_secs(151));
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Unknown
    );
}

#[tokio::test]
async fn paused_then_session_opened_transitions_to_in_session() {
    let clock = Arc::new(ManualClock::new(20_000));
    let presence = DevicePresence::new(
        Arc::new(InMemoryPresenceStore::default()),
        clock.clone(),
        Duration::from_secs(60),
    );
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(150));
    presence.record(12, DevicePresenceSignal::Paused).await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::Reachable
    );
    presence
        .record(
            12,
            DevicePresenceSignal::SessionOpened {
                session_id: "wake-session".to_owned(),
            },
        )
        .await;
    assert_eq!(
        presence.get_many(&[12]).await[&12].state,
        DevicePresenceState::InSession
    );
}

#[tokio::test]
async fn latest_seen_survives_restart_and_heartbeat_writes_are_throttled() {
    let clock = Arc::new(ManualClock::new(5_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    let presence = DevicePresence::new(store.clone(), clock.clone(), Duration::from_secs(60));
    presence.record(12, DevicePresenceSignal::DeviceOta).await;
    assert_eq!(store.write_count(), 1);

    clock.advance(Duration::from_secs(4 * 60));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_count(), 2);
    assert_eq!(
        presence.get_many(&[12]).await[&12].last_seen_at,
        Some(245_000)
    );

    clock.advance(Duration::from_secs(60));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_count(), 2);

    let restarted = DevicePresence::new(store, clock, Duration::from_secs(60));
    let snapshot = &restarted.get_many(&[12]).await[&12];
    assert_eq!(snapshot.state, DevicePresenceState::Unknown);
    assert_eq!(snapshot.last_seen_at, Some(245_000));
}

#[tokio::test]
async fn first_beat_persists_even_when_recent_ota_is_within_write_window() {
    let clock = Arc::new(ManualClock::new(500_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    store.seed(
        12,
        StoredDevicePresence {
            kind: "physical".to_owned(),
            last_seen_at: Some(400_000),
            last_beat_at: None,
        },
    );
    let presence = DevicePresence::new(store.clone(), clock.clone(), Duration::from_secs(60));
    presence.source_connected(true).await;

    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_count(), 1);

    clock.advance(Duration::from_secs(4 * 60));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_count(), 1);

    clock.advance(Duration::from_secs(60));
    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_count(), 2);

    let restarted = DevicePresence::new(store, clock.clone(), Duration::from_secs(60));
    restarted.source_connected(true).await;
    clock.advance(Duration::from_secs(151));
    assert_eq!(
        restarted.get_many(&[12]).await[&12].state,
        DevicePresenceState::Offline
    );
}

#[tokio::test]
async fn failed_first_beat_write_is_retried_on_the_next_beat() {
    let clock = Arc::new(ManualClock::new(500_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    store.seed(
        12,
        StoredDevicePresence {
            kind: "physical".to_owned(),
            last_seen_at: Some(400_000),
            last_beat_at: None,
        },
    );
    store.fail_next_write();
    let presence = DevicePresence::new(store.clone(), clock, Duration::from_secs(60));

    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_attempt_count(), 1);
    assert_eq!(store.write_count(), 0);

    presence.record(12, DevicePresenceSignal::Beat).await;
    assert_eq!(store.write_attempt_count(), 2);
    assert_eq!(store.write_count(), 1);
}

#[tokio::test]
async fn web_assistant_never_reports_reachable_or_offline() {
    let clock = Arc::new(ManualClock::new(20_000));
    let store = Arc::new(InMemoryPresenceStore::default());
    store.seed(
        14,
        StoredDevicePresence {
            kind: "web_assistant".to_owned(),
            last_seen_at: None,
            last_beat_at: Some(1_000),
        },
    );
    let presence = DevicePresence::new(store, clock.clone(), Duration::from_secs(60));
    presence.source_connected(true).await;
    clock.advance(Duration::from_secs(150));
    presence.record(14, DevicePresenceSignal::Beat).await;
    assert_eq!(
        presence.get_many(&[14]).await[&14].state,
        DevicePresenceState::Unknown
    );
}
