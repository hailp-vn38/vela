use crate::database::Database;
use sqlx::{FromRow, QueryBuilder, Sqlite};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex as AsyncMutex;

const WRITE_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// The connection state shown to an Admin for one Device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DevicePresenceState {
    InSession,
    Reachable,
    Offline,
    Unknown,
}

/// Device Presence and the most recent server receipt time, in Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DevicePresenceSnapshot {
    pub state: DevicePresenceState,
    pub last_seen_at: Option<i64>,
}

/// A signal used by the application to update Device Presence.
#[derive(Clone, Debug)]
pub enum DevicePresenceSignal {
    SessionOpened { session_id: String },
    SessionClosed { session_id: String },
    DeviceOta,
    Beat,
    Paused,
}

/// Injectable server time for deterministic Device Presence tests.
pub trait PresenceClock: Send + Sync {
    fn now_ms(&self) -> i64;
}

#[derive(Default)]
pub struct SystemPresenceClock;

impl PresenceClock for SystemPresenceClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(i64::MAX as u128) as i64
    }
}

/// The durable portion of one Device's presence record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredDevicePresence {
    pub kind: String,
    pub last_seen_at: Option<i64>,
    pub last_beat_at: Option<i64>,
}

#[derive(Clone, Debug, thiserror::Error)]
#[error("presence storage failed")]
pub struct PresenceStoreError;

/// Persistence boundary for Device Presence. Implementations must not update Device revision or
/// audit state when recording timestamps.
#[async_trait::async_trait]
pub trait PresenceStore: Send + Sync {
    async fn load(
        &self,
        device_ids: &[i64],
    ) -> Result<HashMap<i64, StoredDevicePresence>, PresenceStoreError>;

    async fn store_seen(
        &self,
        device_id: i64,
        last_seen_at: i64,
        last_beat_at: Option<i64>,
    ) -> Result<(), PresenceStoreError>;
}

#[derive(Clone)]
pub struct SqlitePresenceStore {
    database: Database,
}

impl SqlitePresenceStore {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct PresenceRow {
    id: i64,
    kind: String,
    last_seen_at: Option<i64>,
    last_beat_at: Option<i64>,
}

#[async_trait::async_trait]
impl PresenceStore for SqlitePresenceStore {
    async fn load(
        &self,
        device_ids: &[i64],
    ) -> Result<HashMap<i64, StoredDevicePresence>, PresenceStoreError> {
        if device_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut unique = HashSet::with_capacity(device_ids.len());
        let mut builder = QueryBuilder::<Sqlite>::new(
            "SELECT id, kind, last_seen_at, last_beat_at FROM devices WHERE id IN (",
        );
        {
            let mut separated = builder.separated(",");
            for id in device_ids.iter().copied().filter(|id| unique.insert(*id)) {
                separated.push_bind(id);
            }
        }
        builder.push(")");
        let rows = builder
            .build_query_as::<PresenceRow>()
            .fetch_all(self.database.pool())
            .await
            .map_err(|_| PresenceStoreError)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                (
                    row.id,
                    StoredDevicePresence {
                        kind: row.kind,
                        last_seen_at: row.last_seen_at,
                        last_beat_at: row.last_beat_at,
                    },
                )
            })
            .collect())
    }

    async fn store_seen(
        &self,
        device_id: i64,
        last_seen_at: i64,
        last_beat_at: Option<i64>,
    ) -> Result<(), PresenceStoreError> {
        sqlx::query(
            "UPDATE devices
             SET last_seen_at = ?, last_beat_at = COALESCE(?, last_beat_at)
             WHERE id = ?",
        )
        .bind(last_seen_at)
        .bind(last_beat_at)
        .bind(device_id)
        .execute(self.database.pool())
        .await
        .map_err(|_| PresenceStoreError)?;
        Ok(())
    }
}

/// In-memory adapter used by focused tests and states without a database.
#[derive(Default)]
pub struct InMemoryPresenceStore {
    rows: Mutex<HashMap<i64, StoredDevicePresence>>,
    #[cfg(test)]
    write_count: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    write_attempt_count: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    fail_next_write: std::sync::atomic::AtomicBool,
}

impl InMemoryPresenceStore {
    #[cfg(test)]
    fn seed(&self, device_id: i64, row: StoredDevicePresence) {
        self.rows.lock().unwrap().insert(device_id, row);
    }

    #[cfg(test)]
    fn write_count(&self) -> usize {
        self.write_count.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(test)]
    fn write_attempt_count(&self) -> usize {
        self.write_attempt_count
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(test)]
    fn fail_next_write(&self) {
        self.fail_next_write
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[async_trait::async_trait]
impl PresenceStore for InMemoryPresenceStore {
    async fn load(
        &self,
        device_ids: &[i64],
    ) -> Result<HashMap<i64, StoredDevicePresence>, PresenceStoreError> {
        let rows = self.rows.lock().unwrap();
        Ok(device_ids
            .iter()
            .filter_map(|id| rows.get(id).cloned().map(|row| (*id, row)))
            .collect())
    }

    async fn store_seen(
        &self,
        device_id: i64,
        last_seen_at: i64,
        last_beat_at: Option<i64>,
    ) -> Result<(), PresenceStoreError> {
        #[cfg(test)]
        use std::sync::atomic::Ordering;

        #[cfg(test)]
        self.write_attempt_count.fetch_add(1, Ordering::SeqCst);
        #[cfg(test)]
        if self.fail_next_write.swap(false, Ordering::SeqCst) {
            return Err(PresenceStoreError);
        }
        let mut rows = self.rows.lock().unwrap();
        let row = rows.entry(device_id).or_default();
        if row.kind.is_empty() {
            row.kind = "physical".to_owned();
        }
        row.last_seen_at = Some(last_seen_at);
        if let Some(last_beat_at) = last_beat_at {
            row.last_beat_at = Some(last_beat_at);
        }
        #[cfg(test)]
        self.write_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[derive(Default)]
struct PresenceRuntime {
    kind: String,
    last_seen_at: Option<i64>,
    last_beat_at: Option<i64>,
    last_persisted_at: Option<i64>,
    last_persisted_beat_at: Option<i64>,
    beat_persistence_failed: bool,
    alive_until: Option<i64>,
    session_id: Option<String>,
}

impl PresenceRuntime {
    fn from_stored(row: StoredDevicePresence) -> Self {
        Self {
            kind: row.kind,
            last_seen_at: row.last_seen_at,
            last_beat_at: row.last_beat_at,
            last_persisted_at: row.last_seen_at,
            last_persisted_beat_at: row.last_beat_at,
            ..Self::default()
        }
    }

    fn merge_stored(&mut self, row: StoredDevicePresence) {
        if !row.kind.is_empty() {
            self.kind = row.kind;
        }
        self.last_seen_at = max_timestamp(self.last_seen_at, row.last_seen_at);
        self.last_beat_at = max_timestamp(self.last_beat_at, row.last_beat_at);
        self.last_persisted_at = max_timestamp(self.last_persisted_at, row.last_seen_at);
        self.last_persisted_beat_at = max_timestamp(self.last_persisted_beat_at, row.last_beat_at);
        if self.last_persisted_beat_at == self.last_beat_at {
            self.beat_persistence_failed = false;
        }
    }
}

#[derive(Default)]
struct PresenceRuntimeState {
    devices: HashMap<i64, PresenceRuntime>,
    source_connected: bool,
    source_ready_at: Option<i64>,
}

/// Owns Device Presence rules, in-process liveness leases, session identity, and persistence
/// throttling. Device row IDs are used internally; Device IDs never come from the MQTT payload.
pub struct DevicePresence {
    store: Arc<dyn PresenceStore>,
    clock: Arc<dyn PresenceClock>,
    liveness_window_ms: i64,
    runtime: AsyncMutex<PresenceRuntimeState>,
}

impl DevicePresence {
    pub fn new(
        store: Arc<dyn PresenceStore>,
        clock: Arc<dyn PresenceClock>,
        interval: Duration,
    ) -> Self {
        let liveness_window_ms = interval
            .as_millis()
            .saturating_mul(5)
            .checked_div(2)
            .unwrap_or_default()
            .min(i64::MAX as u128) as i64;
        Self {
            store,
            clock,
            liveness_window_ms,
            runtime: AsyncMutex::new(PresenceRuntimeState::default()),
        }
    }

    /// Records one server-observed Device or broker signal. Storage errors are logged and do not
    /// fail the request/session path.
    pub async fn record(&self, device_id: i64, signal: DevicePresenceSignal) {
        let now = self.clock.now_ms();
        let mut runtime = self.runtime.lock().await;
        if !runtime.devices.contains_key(&device_id) {
            let stored = self.load_many(&[device_id]).await.remove(&device_id);
            runtime.devices.insert(
                device_id,
                stored.map(PresenceRuntime::from_stored).unwrap_or_default(),
            );
        }
        let entry = runtime.devices.get_mut(&device_id).expect("inserted above");
        let mut force_write = false;
        let mut record_signal = true;
        match signal {
            DevicePresenceSignal::SessionOpened { session_id } => {
                entry.session_id = Some(session_id);
            }
            DevicePresenceSignal::SessionClosed { session_id } => {
                if entry.session_id.as_deref() != Some(session_id.as_str()) {
                    // A replaced connection's delayed cleanup must not close the new session or
                    // create a false liveness pulse.
                    record_signal = false;
                } else {
                    entry.session_id = None;
                    entry.alive_until = Some(now.saturating_add(self.liveness_window_ms));
                    force_write = true;
                }
            }
            DevicePresenceSignal::DeviceOta => {}
            DevicePresenceSignal::Beat => {
                entry.last_beat_at = Some(entry.last_beat_at.unwrap_or(i64::MIN).max(now));
                entry.alive_until = Some(now.saturating_add(self.liveness_window_ms));
            }
            DevicePresenceSignal::Paused => {
                entry.alive_until = Some(now.saturating_add(self.liveness_window_ms));
            }
        }
        if !record_signal {
            return;
        }
        entry.last_seen_at = Some(entry.last_seen_at.unwrap_or(i64::MIN).max(now));
        let beat_needs_first_write =
            entry.last_beat_at.is_some() && entry.last_persisted_beat_at.is_none();
        let should_write = force_write
            || beat_needs_first_write
            || entry.beat_persistence_failed
            || entry
                .last_persisted_at
                .is_none_or(|last| now.saturating_sub(last) >= WRITE_INTERVAL.as_millis() as i64);
        if should_write {
            let persisted_seen_at = entry.last_seen_at.unwrap_or(now);
            let persisted_beat_at = entry.last_beat_at;
            match self
                .store
                .store_seen(device_id, persisted_seen_at, persisted_beat_at)
                .await
            {
                Ok(()) => {
                    entry.last_persisted_at = Some(persisted_seen_at);
                    entry.last_persisted_beat_at = persisted_beat_at;
                    entry.beat_persistence_failed = false;
                }
                Err(error) => {
                    if persisted_beat_at.is_some() {
                        entry.beat_persistence_failed = true;
                    }
                    tracing::warn!(
                        event = "device_presence_store_write_failed",
                        device_row_id = device_id,
                        %error,
                        "Device Presence timestamp could not be persisted"
                    );
                }
            }
        }
    }

    /// Reports broker/device-push source availability. Each recovery opens one liveness window
    /// during which a silent source remains unknown, and pre-loss leases are discarded.
    pub async fn source_connected(&self, connected: bool) {
        let now = self.clock.now_ms();
        let mut runtime = self.runtime.lock().await;
        if runtime.source_connected == connected {
            return;
        }
        runtime.source_connected = connected;
        runtime.source_ready_at = connected.then(|| now.saturating_add(self.liveness_window_ms));
        for device in runtime.devices.values_mut() {
            device.alive_until = None;
        }
    }

    /// Returns one batch of states, used for both Admin list and detail reads.
    pub async fn get_many(&self, device_ids: &[i64]) -> HashMap<i64, DevicePresenceSnapshot> {
        let persisted = self.load_many(device_ids).await;
        let now = self.clock.now_ms();
        let mut runtime = self.runtime.lock().await;
        for (&id, row) in &persisted {
            match runtime.devices.get_mut(&id) {
                Some(current) => current.merge_stored(row.clone()),
                None => {
                    runtime
                        .devices
                        .insert(id, PresenceRuntime::from_stored(row.clone()));
                }
            }
        }
        let source_ready = runtime.source_connected
            && runtime
                .source_ready_at
                .is_some_and(|ready_at| now >= ready_at);
        let mut result = HashMap::with_capacity(device_ids.len());
        for id in device_ids.iter().copied() {
            let Some(device) = runtime.devices.get(&id) else {
                result.insert(
                    id,
                    DevicePresenceSnapshot {
                        state: DevicePresenceState::Unknown,
                        last_seen_at: None,
                    },
                );
                continue;
            };
            let state = if device.session_id.is_some() {
                DevicePresenceState::InSession
            } else if device.kind == "web_assistant" {
                DevicePresenceState::Unknown
            } else if source_ready && device.alive_until.is_some_and(|until| now < until) {
                DevicePresenceState::Reachable
            } else if source_ready && device.last_beat_at.is_some() {
                DevicePresenceState::Offline
            } else {
                DevicePresenceState::Unknown
            };
            result.insert(
                id,
                DevicePresenceSnapshot {
                    state,
                    last_seen_at: device.last_seen_at,
                },
            );
        }
        result
    }

    async fn load_many(&self, device_ids: &[i64]) -> HashMap<i64, StoredDevicePresence> {
        match self.store.load(device_ids).await {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(
                    event = "device_presence_store_read_failed",
                    %error,
                    "Device Presence timestamps could not be loaded"
                );
                HashMap::new()
            }
        }
    }
}

fn max_timestamp(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

#[cfg(test)]
#[path = "presence_tests.rs"]
mod tests;
