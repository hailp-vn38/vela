use super::{TOPIC_PREFIX, device_key};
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

const UNKNOWN_KEY_REFRESH_INTERVAL: Duration = Duration::from_secs(30);

pub(super) struct PresenceIngest {
    database: Option<Database>,
    presence: Arc<DevicePresence>,
    device_rows: RwLock<HashMap<String, i64>>,
    last_unknown_refresh: Mutex<Option<Instant>>,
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
                Some(database) => match database.device_presence_identities().await {
                    Ok(rows) => rows
                        .into_iter()
                        .map(|(row_id, device_id)| (device_key(&device_id), row_id))
                        .collect(),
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
            last_unknown_refresh: Mutex::new(None),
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
            tracing::debug!(reason = "invalid_topic", "ignoring Device Presence packet");
            return;
        };
        let decoded: PresencePayload = match serde_json::from_slice(payload) {
            Ok(decoded) => decoded,
            Err(_) => {
                tracing::debug!(
                    reason = "invalid_payload",
                    "ignoring Device Presence packet"
                );
                return;
            }
        };
        if decoded.version != 1 {
            tracing::debug!(
                reason = "unsupported_version",
                "ignoring Device Presence packet"
            );
            return;
        }
        let Some(device_row_id) = self.device_row_id(key).await else {
            tracing::debug!(
                reason = "unknown_device_key",
                "ignoring Device Presence packet"
            );
            return;
        };
        let signal = match decoded.kind {
            PresenceBeatKind::Beat => DevicePresenceSignal::Beat,
            PresenceBeatKind::Paused => DevicePresenceSignal::Paused,
        };
        self.presence.record(device_row_id, signal).await;
    }

    async fn device_row_id(&self, key: &str) -> Option<i64> {
        if let Some(row_id) = self.device_rows.read().unwrap().get(key).copied() {
            return Some(row_id);
        }
        let should_refresh = {
            let mut last = self.last_unknown_refresh.lock().unwrap();
            if last.is_none_or(|at| at.elapsed() >= UNKNOWN_KEY_REFRESH_INTERVAL) {
                *last = Some(Instant::now());
                true
            } else {
                false
            }
        };
        if !should_refresh {
            return None;
        }
        let Some(database) = self.database.as_ref() else {
            return None;
        };
        match database.device_presence_identities().await {
            Ok(rows) => {
                *self.device_rows.write().unwrap() = rows
                    .into_iter()
                    .map(|(row_id, device_id)| (device_key(&device_id), row_id))
                    .collect();
            }
            Err(error) => tracing::debug!(
                event = "device_presence_index_refresh_failed",
                %error,
                "Device Key index refresh failed"
            ),
        }
        self.device_rows.read().unwrap().get(key).copied()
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

fn device_key_from_presence_topic(topic: &str) -> Option<&str> {
    let key = topic
        .strip_prefix(TOPIC_PREFIX)?
        .strip_prefix('/')?
        .strip_suffix("/presence")?;
    (key.len() == 32
        && key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(key)
}

#[cfg(test)]
mod tests {
    use super::device_key_from_presence_topic;

    #[test]
    fn presence_topic_requires_exact_lowercase_device_key_shape() {
        assert_eq!(
            device_key_from_presence_topic(
                "vela/v1/devices/0123456789abcdef0123456789abcdef/presence"
            ),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert!(
            device_key_from_presence_topic(
                "vela/v1/devices/0123456789ABCDEF0123456789ABCDEF/presence"
            )
            .is_none()
        );
        assert!(
            device_key_from_presence_topic(
                "vela/v1/devices/0123456789abcdef0123456789abcdef/extra/presence"
            )
            .is_none()
        );
    }
}
