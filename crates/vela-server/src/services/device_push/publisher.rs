//! Publishing seam of the Device Push Channel: the real MQTT client and the recording test
//! adapter are interchangeable behind [`WakePublisher`].

use async_trait::async_trait;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{mpsc, oneshot};

/// Why a publish failed (the broker never acknowledged the message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakePublishError(pub String);

impl std::fmt::Display for WakePublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Events received by the server's MQTT client. The recording adapter exposes the same seam to
/// tests, which can inject connection changes and Device Presence packets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerEvent {
    Connected,
    Disconnected,
    Publish { topic: String, payload: Vec<u8> },
}

pub(super) struct BrokerEventMessage {
    pub(super) event: BrokerEvent,
    pub(super) processed: Option<oneshot::Sender<()>>,
}

/// Sender shared by the MQTT loop and the recording adapter. Test injections wait until the
/// application has handled the event; production MQTT events are queued without blocking polling.
#[derive(Clone)]
pub struct BrokerEventSink(mpsc::UnboundedSender<BrokerEventMessage>);

impl BrokerEventSink {
    pub(super) fn channel() -> (Self, mpsc::UnboundedReceiver<BrokerEventMessage>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Self(sender), receiver)
    }

    pub(super) fn send(&self, event: BrokerEvent) -> Result<(), WakePublishError> {
        self.0
            .send(BrokerEventMessage {
                event,
                processed: None,
            })
            .map_err(|_| WakePublishError("broker event receiver stopped".into()))
    }

    async fn send_and_wait(&self, event: BrokerEvent) -> Result<(), WakePublishError> {
        let (processed, handled) = oneshot::channel();
        self.0
            .send(BrokerEventMessage {
                event,
                processed: Some(processed),
            })
            .map_err(|_| WakePublishError("broker event receiver stopped".into()))?;
        handled
            .await
            .map_err(|_| WakePublishError("broker event handler stopped".into()))
    }
}

/// Publishes a retained, QoS 1 message to `topic`; `Ok` means the broker acknowledged it.
#[async_trait]
pub trait WakePublisher: Send + Sync {
    async fn publish(&self, topic: &str, payload: Vec<u8>) -> Result<(), WakePublishError>;

    /// Binds the optional inbound event seam. Publishers concerned only with outgoing Wake
    /// Signals may keep the default implementation.
    fn set_event_sink(&self, _sink: BrokerEventSink) {}
}

/// Test adapter: records every publish and can be told to fail.
#[derive(Default)]
pub struct RecordingPublisher {
    published: Mutex<Vec<(String, Vec<u8>)>>,
    failing: AtomicBool,
    event_sink: Mutex<Option<BrokerEventSink>>,
}

impl RecordingPublisher {
    pub fn published(&self) -> Vec<(String, Vec<u8>)> {
        self.published.lock().unwrap().clone()
    }

    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// Delivers one inbound broker event through the same handler used by MQTT, and waits for it
    /// to be processed before returning.
    pub async fn send_broker_event(&self, event: BrokerEvent) -> Result<(), WakePublishError> {
        let sink = self
            .event_sink
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| WakePublishError("broker event sink not bound".into()))?;
        sink.send_and_wait(event).await
    }
}

#[async_trait]
impl WakePublisher for RecordingPublisher {
    async fn publish(&self, topic: &str, payload: Vec<u8>) -> Result<(), WakePublishError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(WakePublishError("recording publisher set to fail".into()));
        }
        self.published
            .lock()
            .unwrap()
            .push((topic.to_owned(), payload));
        Ok(())
    }

    fn set_event_sink(&self, sink: BrokerEventSink) {
        *self.event_sink.lock().unwrap() = Some(sink);
    }
}
