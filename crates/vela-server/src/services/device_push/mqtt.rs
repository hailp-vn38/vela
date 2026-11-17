//! Real MQTT adapter for [`WakePublisher`]: the server's own broker client.

use super::{
    PRESENCE_TOPIC_FILTER,
    publisher::{BrokerEvent, BrokerEventSink, WakePublishError, WakePublisher},
};
use crate::config::parse_device_push_broker_url;
use async_trait::async_trait;
use rumqttc::{Event, MqttOptions, Outgoing, Packet, SubscribeReasonCode, Transport};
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
        let (client, mut eventloop) = rumqttc::AsyncClient::new(options, 64);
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
                            topic: publish.topic,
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
    let mut options = MqttOptions::new(login.username, broker.host, broker.port);
    options.set_credentials(login.username, login.password);
    options.set_keep_alive(Duration::from_secs(login.keepalive_seconds.into()));
    options.set_clean_session(true);
    if broker.tls {
        // rumqttc's default Rustls config uses the platform root store and verifies the
        // certificate name against the broker host used when establishing the connection.
        options.set_transport(Transport::tls_with_default_config());
    }
    Ok(options)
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
                .try_publish(topic, rumqttc::QoS::AtLeastOnce, true, payload)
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
mod tests {
    use super::*;

    fn login(url: &str) -> BrokerLogin<'_> {
        BrokerLogin {
            url,
            username: "vela-server",
            password: "broker-password",
            keepalive_seconds: 60,
        }
    }

    #[test]
    fn mqtt_uses_plain_tcp_and_mqtts_uses_verified_rustls() {
        let _ = rumqttc::tokio_rustls::rustls::crypto::ring::default_provider().install_default();
        let plain = mqtt_options(&login("mqtt://broker.example.test:1883")).unwrap();
        assert_eq!(
            plain.broker_address(),
            ("broker.example.test".to_owned(), 1883)
        );
        assert!(matches!(plain.transport(), Transport::Tcp));

        let secure = mqtt_options(&login("mqtts://broker.example.test:8883")).unwrap();
        assert_eq!(
            secure.broker_address(),
            ("broker.example.test".to_owned(), 8883)
        );
        assert!(matches!(secure.transport(), Transport::Tls(_)));
    }

    #[test]
    fn mqtt_options_accept_host_and_port_without_a_scheme() {
        let options = mqtt_options(&login("broker.example.test:1883")).unwrap();
        assert_eq!(
            options.broker_address(),
            ("broker.example.test".to_owned(), 1883)
        );
        assert!(matches!(options.transport(), Transport::Tcp));
    }
}
