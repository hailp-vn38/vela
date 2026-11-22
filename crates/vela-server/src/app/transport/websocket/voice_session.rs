//! One accepted Voice Session on a WebSocket: its lanes, SessionActor, WebSocket Writer, reminder
//! participation and registry entry, opened together and torn down in one fixed order.
//!
//! The socket task only performs the handshake and reads frames. Everything that must start or
//! stop in a particular order lives here, so that order has one owner:
//!
//! 1. unregister from the Device registry (no new push or replacement can reach the session);
//! 2. drop the reader's ingress sender and wait for SessionActor to finish;
//! 3. stop the reminder worker and report the session closed to the reminder service;
//! 4. close the control and urgent lanes;
//! 5. release the writer's shutdown sender and wait for the writer.
//!
//! Releasing the writer's shutdown sender before the actor has finished would stop the writer
//! mid-drain; awaiting the writer before releasing it deadlocks the drain.
use super::*;
use std::ops::ControlFlow;

pub(super) struct VoiceSession {
    session_id: String,
    features: crate::session::SessionFeatures,
    max_frame_bytes: usize,
    write_timeout: Duration,
    ingress_tx: mpsc::Sender<SessionEvent>,
    control_tx: mpsc::Sender<OutboundMessage>,
    urgent_tx: mpsc::Sender<OutboundMessage>,
    writer_shutdown_tx: tokio::sync::watch::Sender<bool>,
    writer_stopped: tokio::sync::watch::Receiver<bool>,
    activity: Arc<TransportActivity>,
    actor: tokio::task::JoinHandle<()>,
    writer: tokio::task::JoinHandle<()>,
    reminders: SessionReminders,
    registry: Option<DeviceRegistration>,
}

/// What [`VoiceSession::open`] needs besides the admitted runtimes.
pub(super) struct OpenSession<'a> {
    pub(super) sender: futures_util::stream::SplitSink<WebSocket, Message>,
    pub(super) config: &'a AppConfig,
    pub(super) hello: &'a crate::protocol::ClientHello,
    pub(super) features: crate::session::SessionFeatures,
    pub(super) closes: &'a SessionCloseSet,
    /// Ends when ServerHello has entered the control lane.
    pub(super) hello_init_timer: Option<crate::services::provider_runtime::RuntimeTimer>,
    pub(super) socket_started: Instant,
}

impl VoiceSession {
    /// Builds and starts the session, then queues ServerHello. On failure the socket has already
    /// been closed with the right code and there is nothing to tear down.
    pub(super) async fn open(open: OpenSession<'_>, runtimes: SocketRuntimes) -> Option<Self> {
        let OpenSession {
            mut sender,
            config,
            hello,
            features,
            closes,
            hello_init_timer,
            socket_started,
        } = open;
        let write_timeout = Duration::from_millis(config.websocket.write_timeout_ms);
        let session_id = runtimes.session_id;
        let device_db_id = runtimes.profile.device_db_id;
        let metrics = runtimes.metrics;
        let writer_probe = runtimes.writer_probe;
        // The profile stays owned by the connection lifetime. SessionActor receives only the
        // materialized snapshot, its admission-time switch catalog and the External MCP tools it
        // may call, never a Database/pool or a live Device/Agent row.
        let admitted = runtimes.profile.into_admitted_profile();

        let (control_tx, control_rx) = mpsc::channel(config.limits.outbound_control_queue);
        let (urgent_tx, urgent_rx) = mpsc::channel(config.limits.urgent_control_queue);
        let (audio_tx, audio_rx) = mpsc::channel(config.limits.outbound_audio_queue);
        let (writer_event_tx, writer_event_rx) = mpsc::channel(config.limits.session_event_queue);
        let generation_gate = Arc::new(crate::session::GenerationGate::new());
        let (ingress_tx, ingress_rx) = mpsc::channel(config.limits.session_event_queue);
        let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
        // The writer reads this to learn the application stopped it. It must outlive
        // SessionActor's own sender and is released only in `close`; see the module docs.
        let writer_shutdown_tx = shutdown_tx.clone();
        let actor = match SessionActor::new_with_runtimes_and_limiter_and_outbound(
            session_id.clone(),
            control_tx.clone(),
            urgent_tx.clone(),
            audio_tx,
            Arc::clone(&generation_gate),
            shutdown_tx,
            config.max_capture_frames(),
            config.llm.max_history_messages,
            SessionRuntimes {
                job_submit: runtimes.job_submit,
                asr: runtimes.asr,
                vad: runtimes.vad,
                llm: runtimes.llm,
                tts: runtimes.tts,
                active_turn_limiter: runtimes.active_turn_limiter,
                vad_segmenter_config: runtimes.vad_segmenter,
                pre_roll_samples: runtimes.vad_pre_roll_samples,
            },
        ) {
            Ok(actor) => actor,
            Err(error) => {
                debug!(%error, "failed to initialize session audio runtime");
                close_direct(&mut sender, write_timeout, 1011).await;
                return None;
            }
        };
        if actor.job_submit_available_without_tool_support() {
            tracing::warn!(
                event = "voice_job_prerequisite_unavailable",
                code = "llm_tool_calls_unavailable",
                "Admitted Agent has no tool-capable Voice LLM"
            );
        }
        let (pipeline_writer_done, pipeline_writer_terminal) = tokio::sync::watch::channel(false);
        let actor = actor
            .with_runtime_metrics(metrics.clone())
            .with_direct_session_closes(closes.tokens())
            .with_direct_metadata(features.direct_metadata)
            .with_client_direct_speech(
                device_db_id,
                hello.features.direct_tts,
                Arc::clone(&runtimes.active_device_sessions),
            )
            .with_turn_status(features.turn_status)
            .with_tool_status(features.tool_status);
        // The reader also watches the writer: once nothing can reach the peer, there is no session
        // left to read for.
        let writer_stopped = pipeline_writer_terminal.clone();
        let actor = actor.with_pipeline_writer_terminal(pipeline_writer_terminal);
        let actor = actor.with_pilot_admission(runtimes.pilot_admission, features.pipeline_status);
        let pipeline_request = actor.pipeline_request_epoch();
        let actor = actor.with_switch_ingress_limits(
            config.limits.session_event_queue,
            config.websocket.max_frame_bytes,
        );
        let actor = actor.with_voice_admission_wait(runtimes.voice_admission_wait);
        let actor = match actor.with_delivery_runtime_config(config.speech_output.clone()) {
            Ok(actor) => actor,
            Err(error) => {
                debug!(%error, "failed to initialize session speech output");
                close_direct(&mut sender, write_timeout, 1011).await;
                return None;
            }
        };
        let actor = match actor.with_effective_profile(
            admitted.active,
            admitted.switch_catalog,
            admitted.external_mcp,
            config.llm.max_tool_result_chars,
        ) {
            Ok(actor) => actor,
            Err(error) => {
                debug!(%error, "session profile prompt exceeds the system prompt bound");
                close_direct(&mut sender, write_timeout, 1011).await;
                return None;
            }
        };
        let active_device_sessions = runtimes.active_device_sessions;
        let reminders = SessionReminders::start(
            features.reminders,
            runtimes.database.as_ref(),
            &active_device_sessions,
            device_db_id,
            &session_id,
            &ingress_tx,
        );
        // Ticket 10: install Observe only when the Agent policy enables it. Best-effort and
        // admission-time: a resolution/DB failure degrades to `off`, never fails the session.
        let mut actor = actor
            .with_system_mcp(runtimes.system_mcp)
            .with_reminder_tools(runtimes.reminder_tools)
            .with_session_memory(runtimes.session_memory)
            .with_session_wiki(runtimes.session_wiki)
            .with_transcript(runtimes.transcript)
            .with_speaker_observe(runtimes.speaker_observe.clone(), features.speaker_status)
            .with_admission_gate(runtimes.admission_gate)
            .with_reminder_turn_wakeup(
                features
                    .reminders
                    .then(|| Arc::clone(active_device_sessions.scheduler_wakeup())),
            )
            .with_reminder_events(reminders.events())
            .with_client_capabilities(
                features.client_aec,
                crate::session::BargeInPolicy {
                    enabled: config.barge_in.enabled,
                    trust_client_aec_feature: config.barge_in.trust_client_aec_feature,
                },
            )
            .with_device_mcp(features.device_mcp, &config.mcp, vision_capability(config))
            .with_tool_round_limits(crate::tools::limits::ToolRoundLimits::from_config(
                &config.llm.tools,
            ))
            .with_writer(writer_event_rx, writer_probe.clone())
            .with_job_mailbox(ingress_tx.clone());
        let server_hello = serde_json::to_string(&ServerHello::v1(actor.session_id()))
            .expect("ServerHello is serializable");
        if actor.send_control(server_hello).is_err() {
            close_direct(&mut sender, write_timeout, 1011).await;
            return None;
        }
        drop(hello_init_timer);
        let hello_queued = Instant::now();
        actor.start_mcp_discovery();
        let activity = Arc::new(TransportActivity::new());
        let writer = tokio::spawn(
            writer::WebSocketWriter {
                sender,
                activity: Arc::clone(&activity),
                write_timeout,
                ping_period: Duration::from_millis(config.websocket.ping_interval_ms),
                generation_gate,
                pipeline_request,
                writer_events: writer_event_tx,
                probe: writer_probe,
                hello: writer::HelloTelemetry {
                    metrics,
                    connect_started: runtimes.connect_started,
                    socket_started,
                    hello_queued,
                },
                done: pipeline_writer_done,
            }
            .run(writer::WriterLanes {
                urgent: urgent_rx,
                control: control_rx,
                audio: audio_rx,
                shutdown: shutdown_rx,
            })
            .instrument(tracing::Span::current()),
        );

        let registry = if features.registered {
            Some(
                DeviceRegistration::register(
                    active_device_sessions,
                    runtimes.device_presence,
                    device_db_id,
                    &session_id,
                    hello.features.clone(),
                    &ingress_tx,
                    closes.replacement(),
                )
                .await,
            )
        } else {
            None
        };
        let actor = tokio::spawn(actor.run(ingress_rx).instrument(tracing::Span::current()));
        Some(Self {
            session_id,
            features,
            max_frame_bytes: config.websocket.max_frame_bytes,
            write_timeout,
            ingress_tx,
            control_tx,
            urgent_tx,
            writer_shutdown_tx,
            writer_stopped,
            activity,
            actor,
            writer,
            reminders,
            registry,
        })
    }

    /// The idle clock shared with the writer; see [`TransportActivity`].
    pub(super) fn activity(&self) -> &TransportActivity {
        &self.activity
    }

    /// Becomes `true` once the writer has stopped, whatever the reason.
    pub(super) fn writer_stopped(&self) -> tokio::sync::watch::Receiver<bool> {
        self.writer_stopped.clone()
    }

    /// Ends the session for an application reason. The caller stops reading afterwards.
    pub(super) async fn end(&self, reason: CloseReason) {
        match reason {
            // A newer connection of this Device, or the Web Assistant credential, took this
            // session's place: the actor ends it as a security invalidation.
            CloseReason::Replaced => {
                let _ = self
                    .ingress_tx
                    .send(SessionEvent::SecurityInvalidated)
                    .await;
            }
            // A security mutation revoked a snapshot this session pinned: no new dispatch, close
            // 1008, terminal event. The close goes straight to the urgent lane because revocation
            // must not wait behind a full mailbox; the actor's own close is then a no-op for the
            // writer. If the mailbox is gone the event is simply lost, which is the shutdown escape
            // path.
            CloseReason::Revoked => {
                let _ = self.urgent_tx.send(OutboundMessage::Close(1008)).await;
                let _ = self.ingress_tx.try_send(SessionEvent::SecurityInvalidated);
            }
            // The drain deadline reached this session. It closes cleanly: the actor is told to
            // stop, sends its terminal close frame and lets the writer drain. No task is aborted.
            CloseReason::DrainDeadline => {
                info!(
                    event = "ws_controlled_close_issued",
                    "controlled close issued at the shutdown grace deadline"
                );
                let _ = self.ingress_tx.send(SessionEvent::Shutdown).await;
            }
            // The process is finishing outright: this session ends now rather than holding the
            // process open.
            CloseReason::Stopping => {
                let _ = self.ingress_tx.send(SessionEvent::Shutdown).await;
            }
        }
    }

    /// Transport idle (ADR 0020). Bounded like any send: a full urgent lane means the writer is
    /// stuck on the peer, and the write timeout ends that anyway.
    pub(super) async fn end_idle(&self) {
        let _ = timeout(
            self.write_timeout,
            self.urgent_tx.send(OutboundMessage::Close(1001)),
        )
        .await;
    }

    /// One application text frame after the handshake.
    pub(super) async fn on_text(&self, text: &str) -> ControlFlow<()> {
        if text.len() > self.max_frame_bytes {
            let _ = self.urgent_tx.send(OutboundMessage::Close(1009)).await;
            return ControlFlow::Break(());
        }
        match parse_client_message(text) {
            Ok(ClientMessage::Reminder {
                session_id: inbound,
                event,
            }) => {
                if self.features.reminders && inbound == self.session_id {
                    self.reminders.route(event);
                }
                ControlFlow::Continue(())
            }
            Ok(message) => {
                if self
                    .ingress_tx
                    .try_send(SessionEvent::ClientMessage(message))
                    .is_err()
                {
                    let _ = self.urgent_tx.send(OutboundMessage::Close(1013)).await;
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            }
            Err(error) => {
                debug!(%error, "ignored invalid application message after handshake");
                ControlFlow::Continue(())
            }
        }
    }

    /// One binary (audio) frame. A full mailbox drops the frame; it never closes the session.
    pub(super) async fn on_binary(&self, payload: &[u8]) -> ControlFlow<()> {
        if payload.len() > self.max_frame_bytes {
            let _ = self.urgent_tx.send(OutboundMessage::Close(1009)).await;
            return ControlFlow::Break(());
        }
        if self
            .ingress_tx
            .try_send(SessionEvent::ClientAudio(payload.to_vec()))
            .is_err()
        {
            debug!("dropped binary because bounded ingress is full or session is closed");
        }
        ControlFlow::Continue(())
    }

    /// Tears the session down in the order the module docs describe.
    pub(super) async fn close(self) {
        if let Some(registry) = self.registry {
            registry.unregister(&self.session_id).await;
        }
        drop(self.ingress_tx);
        let _ = self.actor.await;
        self.reminders.close().await;
        drop(self.control_tx);
        drop(self.urgent_tx);
        // The actor is gone and no lane can produce another message, so the watch channel's last
        // sender goes too. That is what lets the writer's stop branch complete.
        drop(self.writer_shutdown_tx);
        let _ = self.writer.await;
    }
}

/// This session's place in its Device's active-session registry and presence.
struct DeviceRegistration {
    sessions: Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
    presence: Arc<crate::services::device::presence::DevicePresence>,
    device_db_id: i64,
}

impl DeviceRegistration {
    async fn register(
        sessions: Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
        presence: Arc<crate::services::device::presence::DevicePresence>,
        device_db_id: i64,
        session_id: &str,
        features: crate::protocol::ClientFeatures,
        ingress: &mpsc::Sender<SessionEvent>,
        replacement: CancellationToken,
    ) -> Self {
        sessions.register(
            device_db_id,
            session_id.to_owned(),
            features,
            ingress.clone(),
            replacement,
        );
        presence
            .record(
                device_db_id,
                crate::services::device::presence::DevicePresenceSignal::SessionOpened {
                    session_id: session_id.to_owned(),
                },
            )
            .await;
        Self {
            sessions,
            presence,
            device_db_id,
        }
    }

    /// Presence records the close only when this session was still the registered one: a newer
    /// connection that replaced it owns the Device's presence now.
    async fn unregister(self, session_id: &str) {
        if self.sessions.unregister(self.device_db_id, session_id) {
            self.presence
                .record(
                    self.device_db_id,
                    crate::services::device::presence::DevicePresenceSignal::SessionClosed {
                        session_id: session_id.to_owned(),
                    },
                )
                .await;
        }
    }
}

/// The Device reminder protocol of one session: events in, replies back through the actor's
/// mailbox. It is the notification service's business; this only carries it.
struct SessionReminders {
    events: Option<mpsc::Sender<crate::protocol::ReminderEvent>>,
    worker: Option<tokio::task::JoinHandle<()>>,
    closed: Option<(
        crate::services::notifications::ReminderCoordinator,
        i64,
        String,
    )>,
}

impl SessionReminders {
    /// Takes part only when the session opted into reminders and a database exists.
    fn start(
        enabled: bool,
        database: Option<&Arc<crate::database::Database>>,
        active_device_sessions: &Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
        device_db_id: i64,
        session_id: &str,
        ingress: &mpsc::Sender<SessionEvent>,
    ) -> Self {
        let Some(database) = database.filter(|_| enabled) else {
            return Self {
                events: None,
                worker: None,
                closed: None,
            };
        };
        let coordinator = crate::services::notifications::ReminderCoordinator::from_database(
            (**database).clone(),
            Arc::clone(active_device_sessions),
        );
        let (tx, mut rx) = mpsc::channel::<crate::protocol::ReminderEvent>(8);
        let worker_coordinator = coordinator.clone();
        let sid = session_id.to_owned();
        let ingress = ingress.clone();
        let worker = tokio::spawn(
            async move {
                while let Some(event) = rx.recv().await {
                    if let Some(text) = worker_coordinator
                        .on_device_reminder_event(device_db_id, &sid, event)
                        .await
                        && ingress
                            .try_send(SessionEvent::ReminderControl { text })
                            .is_err()
                    {
                        warn!(
                            subsystem = "notification",
                            event = "reminder_control_dropped",
                            "reminder reply dropped because the session mailbox is full or closed"
                        );
                    }
                }
            }
            .instrument(tracing::Span::current()),
        );
        Self {
            events: Some(tx),
            worker: Some(worker),
            closed: Some((coordinator, device_db_id, session_id.to_owned())),
        }
    }

    /// The sender SessionActor reports server-side playback failures through.
    fn events(&self) -> Option<mpsc::Sender<crate::protocol::ReminderEvent>> {
        self.events.clone()
    }

    fn route(&self, event: crate::protocol::ReminderEvent) {
        if let Some(tx) = &self.events
            && tx.try_send(event).is_err()
        {
            warn!(
                subsystem = "notification",
                event = "reminder_event_dropped",
                "Device reminder event dropped because the reminder queue is full"
            );
        }
    }

    async fn close(self) {
        drop(self.events);
        if let Some(worker) = self.worker {
            let _ = worker.await;
        }
        if let Some((coordinator, device_db_id, session_id)) = self.closed {
            let _ = coordinator
                .on_session_closed(device_db_id, &session_id)
                .await;
        }
    }
}

fn vision_capability(config: &AppConfig) -> Option<crate::tools::device_mcp::VisionCapability> {
    if config.vision.enabled && config.vision.advertise_via_mcp {
        Some(crate::tools::device_mcp::VisionCapability {
            url: config.vision.public_url.as_ref()?.to_string(),
            token: config.auth.token.clone(),
        })
    } else {
        None
    }
}
