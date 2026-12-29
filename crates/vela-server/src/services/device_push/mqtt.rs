//! Real MQTT adapter for [`WakePublisher`]: the server's own broker client.

use super::{
    PRESENCE_TOPIC_FILTER,
    publisher::{BrokerEvent, BrokerEventSink, WakePublishError, WakePublisher},
};
use crate::config::parse_device_push_broker_url;
use async_trait::async_trait;
use rumqttc::{
    Event, MqttOptions, Outgoing, Packet, SubscribeReasonCode, Transport, tokio_rustls::rustls,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const RECONNECT_DELAY: Duration = Duration::from_secs(2);
/// How long a publish waits for the broker's PUBACK before it counts as failed.
const ACK_TIMEOUT: Duration = Duration::from_secs(5);

/// How the server's own client reaches and logs in to the broker.
pub(super) struct BrokerLogin<'a> {
    /// `mqtt://host:port`, `mqtts://host:port`, or `host:port`.
    pub url: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    pub keepalive_seconds: u32,
}

type AckSender = oneshot::Sender<Result<(), WakePublishError>>;

/// Publishes waiting for the broker. The session is clean, so nothing unacknowledged survives
/// a reconnect: a lost connection fails every waiter instead of leaving it to time out.
#[derive(Default)]
struct Acks {
    connected: bool,
    /// Handed to the client, not yet written to the socket (in request order).
    queued: VecDeque<AckSender>,
    /// Written with this packet id, awaiting PUBACK.
    in_flight: HashMap<u16, AckSender>,
}

impl Acks {
    fn fail_all(&mut self, reason: &str) {
        for waiter in self
            .queued
            .drain(..)
            .chain(self.in_flight.drain().map(|(_, w)| w))
        {
            let _ = waiter.send(Err(WakePublishError(reason.to_owned())));
        }
    }
}

/// An MQTT client that reconnects on its own and publishes QoS 1, retained.
pub(super) struct MqttPublisher {
    client: rumqttc::AsyncClient,
    acks: Arc<Mutex<Acks>>,
}

impl MqttPublisher {
    /// Spawns the connection task, which stops when `stopping` is cancelled.
    pub(super) fn start(
        login: BrokerLogin<'_>,
        stopping: CancellationToken,
        event_sink: BrokerEventSink,
        subscribe_presence: bool,
    ) -> Result<Self, WakePublishError> {
        let options = mqtt_options(&login)?;
        let (client, mut eventloop) = rumqttc::AsyncClient::builder(options)
            .capacity(64)
            .try_build()
            .map_err(|err| WakePublishError(format!("invalid MQTT options: {err}")))?;
        let acks = Arc::new(Mutex::new(Acks::default()));
        let shared = Arc::clone(&acks);
        let event_client = client.clone();
        tokio::spawn(async move {
            let mut initial_failure_logged = false;
            loop {
                let event = tokio::select! {
                    _ = stopping.cancelled() => return,
                    event = eventloop.poll() => event,
                };
                match event {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        initial_failure_logged = false;
                        shared.lock().unwrap().connected = true;
                        if !subscribe_presence {
                            let _ = event_sink.send(BrokerEvent::Connected);
                        } else if let Err(err) = event_client
                            .try_subscribe(PRESENCE_TOPIC_FILTER, rumqttc::QoS::AtMostOnce)
                        {
                            // Without the subscription the beat source is not active, so the
                            // presence module must keep reading `unknown` rather than `offline`.
                            tracing::warn!(error = %err, "could not subscribe to Device Presence topics");
                        }
                    }
                    Ok(Event::Incoming(Packet::SubAck(ack))) => {
                        if ack
                            .return_codes
                            .iter()
                            .all(|code| matches!(code, SubscribeReasonCode::Success(_)))
                        {
                            let _ = event_sink.send(BrokerEvent::Connected);
                        } else {
                            tracing::warn!("broker rejected the Device Presence subscription");
                        }
                    }
                    Ok(Event::Incoming(Packet::Publish(publish))) => {
                        let _ = event_sink.send(BrokerEvent::Publish {
                            topic: String::from_utf8_lossy(&publish.topic).into_owned(),
                            payload: publish.payload.to_vec(),
                        });
                    }
                    Ok(Event::Outgoing(Outgoing::Publish(packet_id))) => {
                        let mut acks = shared.lock().unwrap();
                        if let Some(waiter) = acks.queued.pop_front() {
                            acks.in_flight.insert(packet_id, waiter);
                        }
                    }
                    Ok(Event::Incoming(Packet::PubAck(ack))) => {
                        if let Some(waiter) = shared.lock().unwrap().in_flight.remove(&ack.pkid) {
                            let _ = waiter.send(Ok(()));
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        let was_connected = {
                            let mut acks = shared.lock().unwrap();
                            acks.fail_all("broker connection lost before acknowledgement");
                            std::mem::replace(&mut acks.connected, false)
                        };
                        if was_connected {
                            let _ = event_sink.send(BrokerEvent::Disconnected);
                        }
                        if was_connected || !initial_failure_logged {
                            tracing::warn!(error = %err, "device push broker connection failed; reconnecting");
                            initial_failure_logged = true;
                        } else {
                            tracing::debug!(error = %err, "device push broker connection retry failed");
                        }
                        tokio::select! {
                            _ = stopping.cancelled() => return,
                            _ = tokio::time::sleep(RECONNECT_DELAY) => {}
                        }
                    }
                }
            }
        });
        Ok(Self { client, acks })
    }
}

fn mqtt_options(login: &BrokerLogin<'_>) -> Result<MqttOptions, WakePublishError> {
    let broker = parse_device_push_broker_url(login.url)
        .map_err(|reason| WakePublishError(format!("invalid broker_url: {reason}")))?;
    let mut options = MqttOptions::new(login.username, (broker.host, broker.port));
    options.set_credentials(login.username, login.password.to_owned());
    options.set_keep_alive(login.keepalive_seconds.try_into().unwrap_or(u16::MAX));
    options.set_clean_session(true);
    if broker.tls {
        options.set_transport(Transport::tls_with_config(tls_config()?.into()));
    }
    Ok(options)
}

/// Rustls config that trusts the platform root store and checks the certificate name
/// against the broker host. Unlike rumqttc's default config, an unreadable root store
/// becomes an error here instead of a panic.
fn tls_config() -> Result<rustls::ClientConfig, WakePublishError> {
    let loaded = rustls_native_certs::load_native_certs();
    let mut roots = rustls::RootCertStore::empty();
    let (added, _) = roots.add_parsable_certificates(loaded.certs);
    if added == 0 {
        let reason = loaded
            .errors
            .first()
            .map_or_else(|| "store is empty".to_owned(), ToString::to_string);
        return Err(WakePublishError(format!(
            "no usable platform root certificates: {reason}"
        )));
    }
    Ok(rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

#[async_trait]
impl WakePublisher for MqttPublisher {
    async fn publish(&self, topic: &str, payload: Vec<u8>) -> Result<(), WakePublishError> {
        let (sender, acknowledged) = oneshot::channel();
        {
            // Queue the waiter and the request under one lock so their orders match.
            let mut acks = self.acks.lock().unwrap();
            if !acks.connected {
                return Err(WakePublishError("broker not connected".into()));
            }
            self.client
                .try_publish(
                    topic,
                    payload,
                    rumqttc::PublishOptions::at_least_once().retained(),
                )
                .map_err(|err| WakePublishError(err.to_string()))?;
            acks.queued.push_back(sender);
        }
        match tokio::time::timeout(ACK_TIMEOUT, acknowledged).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(WakePublishError("broker client stopped".into())),
            Err(_) => Err(WakePublishError(
                "broker did not acknowledge in time".into(),
            )),
        }
    }
}

#[cfg(test)]
#[path = "mqtt_tests.rs"]
mod tests;
