use super::{device_key, device_key_from_topic};
use crate::{
    database::Database,
    services::{device::presence::DevicePresence, device::presence::DevicePresenceSignal},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::publisher::{BrokerEvent, BrokerEventMessage};

/// Admission and Device kind changes become visible to MQTT ingest within this interval.
const DEVICE_KEY_INDEX_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const IGNORED_PACKET_LOG_INTERVAL: Duration = Duration::from_secs(30);

pub(super) struct PresenceIngest {
    database: Option<Database>,
    presence: Arc<DevicePresence>,
    device_rows: RwLock<HashMap<String, i64>>,
    last_index_refresh: Mutex<Option<Instant>>,
    last_ignored_logs: Mutex<HashMap<&'static str, Instant>>,
    enabled: bool,
}

impl PresenceIngest {
    pub(super) async fn load(
        database: Option<Database>,
        presence: Arc<DevicePresence>,
        enabled: bool,
    ) -> Self {
        let index = if enabled {
            match database.as_ref() {
                Some(database) => match load_device_rows(database).await {
                    Ok(rows) => rows,
                    Err(error) => {
                        tracing::warn!(
                            event = "device_presence_index_load_failed",
                            %error,
                            "Device Key index could not be loaded"
                        );
                        HashMap::new()
                    }
                },
                None => HashMap::new(),
            }
        } else {
            HashMap::new()
        };
        presence.source_connected(false).await;
        Self {
            database,
            presence,
            device_rows: RwLock::new(index),
            last_index_refresh: Mutex::new(None),
            last_ignored_logs: Mutex::new(HashMap::new()),
            enabled,
        }
    }

    pub(super) async fn run(
        self: Arc<Self>,
        mut events: mpsc::UnboundedReceiver<BrokerEventMessage>,
        stopping: CancellationToken,
    ) {
        loop {
            let message = tokio::select! {
                _ = stopping.cancelled() => return,
                message = events.recv() => message,
            };
            let Some(message) = message else {
                return;
            };
            self.handle(message.event).await;
            if let Some(processed) = message.processed {
                let _ = processed.send(());
            }
        }
    }

    async fn handle(&self, event: BrokerEvent) {
        if !self.enabled {
            return;
        }
        match event {
            BrokerEvent::Connected => self.presence.source_connected(true).await,
            BrokerEvent::Disconnected => self.presence.source_connected(false).await,
            BrokerEvent::Publish { topic, payload } => {
                self.handle_publish(&topic, &payload).await;
            }
        }
    }

    async fn handle_publish(&self, topic: &str, payload: &[u8]) {
        let Some(key) = device_key_from_presence_topic(topic) else {
            self.debug_ignored("invalid_topic");
            return;
        };
        let decoded: PresencePayload = match serde_json::from_slice(payload) {
            Ok(decoded) => decoded,
            Err(_) => {
                self.debug_ignored("invalid_payload");
                return;
            }
        };
        if decoded.version != 1 {
            self.debug_ignored("unsupported_version");
            return;
        }
        let Some(device_row_id) = self.device_row_id(key).await else {
            self.debug_ignored("unregistered_or_ineligible_device_key");
            return;
        };
        let signal = match decoded.kind {
            PresenceBeatKind::Beat => DevicePresenceSignal::Beat,
            PresenceBeatKind::Paused => DevicePresenceSignal::Paused,
        };
        self.presence.record(device_row_id, signal).await;
    }

    async fn device_row_id(&self, key: &str) -> Option<i64> {
        let should_refresh = {
            let mut last = self.last_index_refresh.lock().unwrap();
            if last.is_none_or(|at| at.elapsed() >= DEVICE_KEY_INDEX_REFRESH_INTERVAL) {
                *last = Some(Instant::now());
                true
            } else {
                false
            }
        };
        if should_refresh && let Some(database) = self.database.as_ref() {
            match load_device_rows(database).await {
                Ok(rows) => {
                    *self.device_rows.write().unwrap() = rows;
                }
                Err(error) => tracing::debug!(
                    event = "device_presence_index_refresh_failed",
                    %error,
                    "Device Key index refresh failed"
                ),
            }
        }
        self.device_rows.read().unwrap().get(key).copied()
    }

    fn debug_ignored(&self, reason: &'static str) {
        let mut last_logs = self.last_ignored_logs.lock().unwrap();
        if last_logs
            .get(reason)
            .is_none_or(|at| at.elapsed() >= IGNORED_PACKET_LOG_INTERVAL)
        {
            last_logs.insert(reason, Instant::now());
            tracing::debug!(reason = reason, "ignoring Device Presence packet");
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresencePayload {
    #[serde(rename = "v")]
    version: u32,
    #[serde(rename = "type")]
    kind: PresenceBeatKind,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum PresenceBeatKind {
    Beat,
    Paused,
}

/// Maps each eligible physical Device Key to its Device row, the only way a topic is tied to a
/// registered, admitted physical Device.
async fn load_device_rows(database: &Database) -> Result<HashMap<String, i64>, sqlx::Error> {
    Ok(database
        .device_presence_identities()
        .await?
        .into_iter()
        .map(|(row_id, device_id)| (device_key(&device_id), row_id))
        .collect())
}

/// Device Keys are minted lowercase, so only lowercase Presence Beat topics can match a Device.
fn device_key_from_presence_topic(topic: &str) -> Option<&str> {
    let key = device_key_from_topic(topic, "/presence")?;
    key.bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        .then_some(key)
}

#[cfg(test)]
#[path = "presence_tests.rs"]
mod tests;
