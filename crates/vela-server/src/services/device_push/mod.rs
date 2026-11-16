//! Device Push Channel: every convention of the channel and the three things callers may ask.
//!
//! - OTA asks for a registered Device's connection details ([`DevicePush::credentials`]).
//! - The reminder scheduler asks to wake a Device ([`DevicePush::send_wake_signal`]).
//! - The broker asks who may connect and touch a topic ([`DevicePush::authenticate`],
//!   [`DevicePush::authorize_topic`]).
//!
//! Topic names, the Device Key, password derivation, the Wake Signal payload, the service
//! account and the broker connection stay inside so those callers cannot drift apart. The
//! module exists only when `[device_push]` is enabled.

mod mqtt;
mod presence;
mod publisher;

pub use publisher::{
    BrokerEvent, BrokerEventSink, RecordingPublisher, WakePublishError, WakePublisher,
};

use crate::config::DevicePushConfig;
use crate::{database::Database, services::device::presence::DevicePresence};
use ring::hmac;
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
const PASSWORD_VERSION: &str = "v1";
const WAKE_SIGNAL_VERSION: u32 = 1;
const SERVICE_USERNAME: &str = "vela-server";
/// Same-origin path of the web proxy in front of the broker's WebSocket listener.
const WEB_ENDPOINT: &str = "/mqtt-ws";
/// Domain-separation label for the service account's derived key. The service password is
/// HMAC(HMAC(secret, label), "v1:vela-server"), so it can never collide with a Device password,
/// which is HMAC(secret, "v1:<device id>").
const SERVICE_KEY_LABEL: &str = "vela-device-push/service-key";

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

/// Who a broker question is about, once the channel's own rules are satisfied.
#[derive(Debug, PartialEq, Eq)]
pub enum BrokerClient<'a> {
    /// The server's own account: allowed as is.
    Service,
    /// A Device, by Device ID: allowed only while Device Admission still reports it registered.
    Device(&'a str),
}

pub struct DevicePush {
    endpoint: String,
    broker_url: String,
    keepalive: u32,
    presence_interval: u32,
    key: hmac::Key,
    service_key: hmac::Key,
    publisher: OnceLock<Arc<dyn WakePublisher>>,
    presence_ingest_started: AtomicBool,
}

impl DevicePush {
    /// `None` when the feature is disabled; callers then behave as if the module did not exist.
    pub fn from_config(config: &DevicePushConfig) -> Option<Self> {
        config.enabled.then(|| {
            let key = hmac::Key::new(hmac::HMAC_SHA256, config.secret.expose().as_bytes());
            let service_key = hmac::Key::new(
                hmac::HMAC_SHA256,
                hmac::sign(&key, SERVICE_KEY_LABEL.as_bytes()).as_ref(),
            );
            Self {
                endpoint: config.endpoint.clone(),
                broker_url: config.broker_url.clone(),
                keepalive: config.keepalive_seconds,
                presence_interval: config.presence_interval_seconds,
                key,
                service_key,
                publisher: OnceLock::new(),
                presence_ingest_started: AtomicBool::new(false),
            }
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
            presence::PresenceIngest::load(database, presence, self.presence_interval != 0).await,
        );
        tokio::spawn(ingest.run(receiver, stopping.clone()));
        if let Some(publisher) = self.publisher.get() {
            publisher.set_event_sink(event_sink);
            return Ok(());
        }
        let client = mqtt::MqttPublisher::start(
            mqtt::BrokerLogin {
                url: &self.broker_url,
                username: SERVICE_USERNAME,
                password: &self.service_password(),
                keepalive_seconds: self.keepalive,
            },
            stopping,
            event_sink,
            self.presence_interval != 0,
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
    /// client id so two tabs never take each other's connection over; the broker checks the
    /// Device's username, password and topic, not the client id. `endpoint` is the same-origin
    /// path the web proxy forwards to the broker's WebSocket listener.
    pub fn web_credentials(&self, device_id: &str, tab_id: &str) -> Option<PushCredentials> {
        self.credentials_with_client_id(
            device_id,
            format!("{CLIENT_ID_PREFIX}web-{tab_id}"),
            WEB_ENDPOINT.to_owned(),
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
        (device_id != SERVICE_USERNAME).then(|| PushCredentials {
            endpoint,
            client_id,
            username: device_id.to_owned(),
            password: self.device_password(device_id),
            keepalive: self.keepalive,
            topic: Self::signal_topic(device_id),
            presence: (supports_presence && self.presence_interval != 0).then(|| {
                PresenceCredentials {
                    topic: Self::presence_topic(device_id),
                    interval: self.presence_interval,
                }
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

    /// Broker question "may this client connect?". The password is checked in constant time.
    pub fn authenticate<'a>(&self, username: &'a str, password: &str) -> Option<BrokerClient<'a>> {
        let (key, client) = if username == SERVICE_USERNAME {
            (&self.service_key, BrokerClient::Service)
        } else {
            (&self.key, BrokerClient::Device(username))
        };
        let presented = unhex(password)?;
        hmac::verify(key, password_message(username).as_bytes(), &presented)
            .is_ok()
            .then_some(client)
    }

    /// Broker question "may this client use this topic?" (`access_code` is mosquitto's `acc`).
    /// Devices may read/subscribe their own `signal` topic and publish only to their own
    /// `presence` topic; the service account may publish `signal` and read Presence Beat topics.
    pub fn authorize_topic<'a>(
        &self,
        username: &'a str,
        topic: &str,
        access_code: i64,
    ) -> Option<BrokerClient<'a>> {
        let access = TopicAccess::from_code(access_code)?;
        if username == SERVICE_USERNAME {
            let allowed = match access {
                TopicAccess::Write => is_signal_topic(topic),
                TopicAccess::Read => self.presence_interval != 0 && is_presence_topic(topic),
                TopicAccess::Subscribe => {
                    self.presence_interval != 0 && topic == PRESENCE_TOPIC_FILTER
                }
                TopicAccess::ReadWrite => false,
            };
            return allowed.then_some(BrokerClient::Service);
        }
        let allowed = match access {
            TopicAccess::Write => {
                self.presence_interval != 0 && topic == Self::presence_topic(username)
            }
            TopicAccess::Read | TopicAccess::Subscribe => topic == Self::signal_topic(username),
            TopicAccess::ReadWrite => false,
        };
        allowed.then_some(BrokerClient::Device(username))
    }

    /// The one server→Device topic of a Device.
    pub fn signal_topic(device_id: &str) -> String {
        format!("{TOPIC_PREFIX}/{}/signal", device_key(device_id))
    }

    /// The one Device→server Presence Beat topic of a Device.
    pub fn presence_topic(device_id: &str) -> String {
        format!("{TOPIC_PREFIX}/{}/presence", device_key(device_id))
    }

    fn device_password(&self, device_id: &str) -> String {
        hex(hmac::sign(&self.key, password_message(device_id).as_bytes()).as_ref())
    }

    fn service_password(&self) -> String {
        hex(hmac::sign(
            &self.service_key,
            password_message(SERVICE_USERNAME).as_bytes(),
        )
        .as_ref())
    }
}

/// What a broker password signs: a version prefix and the username.
fn password_message(username: &str) -> String {
    format!("{PASSWORD_VERSION}:{username}")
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

/// What the broker is asking to do with a topic (mosquitto ACL `acc` values).
#[derive(Clone, Copy, PartialEq, Eq)]
enum TopicAccess {
    Read,
    Write,
    ReadWrite,
    Subscribe,
}

impl TopicAccess {
    fn from_code(code: i64) -> Option<Self> {
        match code {
            1 => Some(Self::Read),
            2 => Some(Self::Write),
            3 => Some(Self::ReadWrite),
            4 => Some(Self::Subscribe),
            _ => None,
        }
    }
}

/// Device Key: first 32 hex characters of SHA-256(device_id), a topic-safe stand-in for any
/// Device ID.
fn device_key(device_id: &str) -> String {
    hex(&Sha256::digest(device_id.as_bytes()))[..32].to_owned()
}

fn is_signal_topic(topic: &str) -> bool {
    is_device_topic(topic, "/signal")
}

fn is_presence_topic(topic: &str) -> bool {
    is_device_topic(topic, "/presence")
}

fn is_device_topic(topic: &str, suffix: &str) -> bool {
    topic
        .strip_prefix(TOPIC_PREFIX)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|key| key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push() -> DevicePush {
        let config: DevicePushConfig = toml::from_str(
            "enabled = true\nendpoint = \"h:8883\"\nbroker_url = \"mqtt://b:1883\"\n\
             secret = \"unit-test-secret-0123456789-abcdefghij\"",
        )
        .expect("config parses");
        DevicePush::from_config(&config).expect("enabled")
    }

    #[test]
    fn web_credentials_share_the_device_login_but_get_their_own_client_id() {
        let push = push();
        let device = push
            .credentials_for_ota("web_assistant_1", false)
            .expect("device");
        let tab_a = push
            .web_credentials("web_assistant_1", "aaa")
            .expect("tab a");
        let tab_b = push
            .web_credentials("web_assistant_1", "bbb")
            .expect("tab b");
        assert_eq!(tab_a.username, device.username);
        assert_eq!(tab_a.password, device.password);
        assert_eq!(tab_a.topic, device.topic);
        assert!(device.presence.is_none());
        assert_ne!(tab_a.client_id, tab_b.client_id);
        assert_eq!(tab_a.endpoint, "/mqtt-ws");
        assert!(
            push.authenticate(&tab_a.username, &tab_a.password)
                .is_some()
        );
        assert!(push.web_credentials("vela-server", "aaa").is_none());
    }
}
