//! Device Push Channel: topic conventions, connection credentials, wake publishing and presence ingest.
//!
//! - OTA and Web Assistant ask for broker connection credentials.
//! - The reminder scheduler asks to wake a Device ([`DevicePush::send_wake_signal`]).
//! - Presence ingest receives Device Presence Beats from the broker.
//!
//! Topic names, the Device Key, Wake Signal payload and broker connection stay inside so callers
//! cannot drift apart. The module exists only when `[device_push]` is enabled.

mod mqtt;
mod presence;
mod publisher;

pub use publisher::{
    BrokerEvent, BrokerEventSink, RecordingPublisher, WakePublishError, WakePublisher,
};

use crate::config::DevicePushConfig;
use crate::{database::Database, services::device::presence::DevicePresence};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use tokio_util::sync::CancellationToken;

const TOPIC_PREFIX: &str = "vela/v1/devices";
const PRESENCE_TOPIC_FILTER: &str = "vela/v1/devices/+/presence";
const CLIENT_ID_PREFIX: &str = "vela-";
const WAKE_SIGNAL_VERSION: u32 = 1;

/// Connection details a registered Device needs to reach the broker (the OTA `push` block).
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PushCredentials {
    pub endpoint: String,
    pub client_id: String,
    pub username: String,
    pub password: String,
    pub keepalive: u32,
    pub topic: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<PresenceCredentials>,
}

/// OTA details for the Device→server Presence Beat topic.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PresenceCredentials {
    pub topic: String,
    pub interval: u32,
}

pub struct DevicePush {
    endpoint: String,
    broker_url: String,
    broker_username: String,
    broker_password: String,
    client_username: String,
    client_password: String,
    web_endpoint: String,
    keepalive: u32,
    presence_interval: u32,
    publisher: OnceLock<Arc<dyn WakePublisher>>,
    presence_ingest_started: AtomicBool,
}

impl DevicePush {
    /// `None` when the feature is disabled; callers then behave as if the module did not exist.
    pub fn from_config(config: &DevicePushConfig) -> Option<Self> {
        config.enabled.then(|| Self {
            endpoint: config.endpoint.clone(),
            broker_url: config.broker_url.clone(),
            broker_username: config.broker_username.clone(),
            broker_password: config.broker_password.expose().to_owned(),
            client_username: config.client_username.clone(),
            client_password: config.client_password.expose().to_owned(),
            web_endpoint: config.web_endpoint.clone(),
            keepalive: config.keepalive_seconds,
            presence_interval: config.presence_interval_seconds,
            publisher: OnceLock::new(),
            presence_ingest_started: AtomicBool::new(false),
        })
    }

    /// Like [`Self::from_config`], publishing through `publisher` instead of a broker (tests).
    pub fn with_publisher(
        config: &DevicePushConfig,
        publisher: Arc<dyn WakePublisher>,
    ) -> Option<Self> {
        let push = Self::from_config(config)?;
        let _ = push.publisher.set(publisher);
        Some(push)
    }

    /// Starts the server's broker client and Presence Beat consumer. The consumer builds a
    /// Device Key index before it accepts events, reconnects with the client, and stops when
    /// `stopping` is cancelled. An unreachable broker is not a startup failure.
    pub async fn connect_broker(
        &self,
        stopping: CancellationToken,
        database: Option<Database>,
        presence: Arc<DevicePresence>,
    ) -> Result<(), WakePublishError> {
        if self.presence_ingest_started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let (event_sink, receiver) = publisher::BrokerEventSink::channel();
        let ingest = Arc::new(
            presence::PresenceIngest::load(database, presence, self.presence_enabled()).await,
        );
        tokio::spawn(ingest.run(receiver, stopping.clone()));
        if let Some(publisher) = self.publisher.get() {
            publisher.set_event_sink(event_sink);
            return Ok(());
        }
        let client = mqtt::MqttPublisher::start(
            mqtt::BrokerLogin {
                url: &self.broker_url,
                username: &self.broker_username,
                password: &self.broker_password,
                keepalive_seconds: self.keepalive,
            },
            stopping,
            event_sink,
            self.presence_enabled(),
        )?;
        let _ = self.publisher.set(Arc::new(client));
        Ok(())
    }

    /// Credentials for an OTA grant. Web Assistant Devices use the channel for Wake Signal but
    /// do not emit firmware Presence Beats.
    pub fn credentials_for_ota(
        &self,
        device_id: &str,
        supports_presence: bool,
    ) -> Option<PushCredentials> {
        self.credentials_with_client_id(
            device_id,
            format!("{CLIENT_ID_PREFIX}{}", device_key(device_id)),
            self.endpoint.clone(),
            supports_presence,
        )
    }

    /// Connection details for a browser tab of the Web Assistant Device. Each tab gets its own
    /// client id so two tabs never take each other's connection over.
    pub fn web_credentials(&self, device_id: &str, tab_id: &str) -> Option<PushCredentials> {
        self.credentials_with_client_id(
            device_id,
            format!("{CLIENT_ID_PREFIX}web-{tab_id}"),
            self.web_endpoint.clone(),
            false,
        )
    }

    fn credentials_with_client_id(
        &self,
        device_id: &str,
        client_id: String,
        endpoint: String,
        supports_presence: bool,
    ) -> Option<PushCredentials> {
        Some(PushCredentials {
            endpoint,
            client_id,
            username: self.client_username.clone(),
            password: self.client_password.clone(),
            keepalive: self.keepalive,
            topic: Self::signal_topic(device_id),
            presence: (supports_presence && self.presence_enabled()).then(|| PresenceCredentials {
                topic: Self::presence_topic(device_id),
                interval: self.presence_interval,
            }),
        })
    }

    /// Publishes a Wake Signal (QoS 1, retained) to the Device. Returns once the broker
    /// acknowledged it, or with the reason it did not.
    pub async fn send_wake_signal(
        &self,
        device_id: &str,
        wake: WakeRequest<'_>,
    ) -> Result<(), WakePublishError> {
        let Some(publisher) = self.publisher.get() else {
            return Err(WakePublishError("broker client not started".into()));
        };
        let payload = serde_json::to_vec(&WakeSignal {
            v: WAKE_SIGNAL_VERSION,
            kind: "wake",
            id: wake.reminder_id,
            at: wake.trigger_at_ms,
            expires_at: wake.expires_at_ms,
        })
        .expect("wake signal serializes");
        publisher
            .publish(&Self::signal_topic(device_id), payload)
            .await
    }

    /// Whether Presence Beats are configured (a zero interval turns the feature off).
    pub fn presence_enabled(&self) -> bool {
        self.presence_interval != 0
    }

    /// The one server→Device topic of a Device.
    pub fn signal_topic(device_id: &str) -> String {
        format!("{TOPIC_PREFIX}/{}/signal", device_key(device_id))
    }

    /// The one Device→server Presence Beat topic of a Device.
    pub fn presence_topic(device_id: &str) -> String {
        format!("{TOPIC_PREFIX}/{}/presence", device_key(device_id))
    }
}

/// What one Wake Signal is about.
#[derive(Clone, Copy, Debug)]
pub struct WakeRequest<'a> {
    pub reminder_id: &'a str,
    /// The due moment or retry checkpoint this signal stands for. Together with the Reminder
    /// it identifies the signal, so a Device can tell a new one from a retained copy of one
    /// it already handled.
    pub trigger_at_ms: i64,
    /// Last moment the Reminder can still be delivered.
    pub expires_at_ms: i64,
}

/// Wake Signal payload. Carries no Reminder content, only identifiers and an expiry.
#[derive(Serialize)]
struct WakeSignal<'a> {
    v: u32,
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
    at: i64,
    expires_at: i64,
}

/// Device Key: first 32 hex characters of SHA-256(device_id), a topic-safe stand-in for any
/// Device ID.
fn device_key(device_id: &str) -> String {
    hex(&Sha256::digest(device_id.as_bytes()))[..32].to_owned()
}

pub(super) fn device_key_from_topic<'a>(topic: &'a str, suffix: &str) -> Option<&'a str> {
    let key = topic
        .strip_prefix(TOPIC_PREFIX)?
        .strip_prefix('/')?
        .strip_suffix(suffix)?;
    (key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(key)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
