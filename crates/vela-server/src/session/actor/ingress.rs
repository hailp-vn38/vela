use super::*;

/// Step cadence while anything is in flight. Paced speech output and worker events rely on it.
const ACTIVE_STEP: std::time::Duration = std::time::Duration::from_millis(1);
/// Step cadence of a quiescent session; see [`SessionActor::is_quiescent`].
const QUIESCENT_STEP: std::time::Duration = std::time::Duration::from_millis(20);

impl SessionActor {
    /// Deterministic test helper: advances the runtime router then drains this session mailbox.
    pub fn pump_workers(&mut self) {
        self.asr_runtime.supervise_pending();
        self.vad_runtime.supervise_pending();
        self.drain_worker_events();
        self.drain_speech_output();
    }

    pub(super) fn drain_worker_events(&mut self) {
        self.drain_writer_events(OutcomeDrain::Always);
        self.drain_provider_events();
    }

    /// The periodic drain. A test harness may withhold already-reported turn outcomes from it,
    /// leaving client ingress as the only path that can apply one; see [`OutcomeDrain`].
    pub(super) fn drain_reported_outcomes(&mut self) {
        self.drain_writer_events(OutcomeDrain::Periodic);
        self.drain_provider_events();
    }

    fn drain_provider_events(&mut self) {
        self.reap_cancelled_device_calls();
        self.expire_mcp_requests();
        // External Tool Calls complete out of band, so their results are collected before anything
        // else: applying one can start the next call of the round, or the next round's LLM request,
        // and both belong in this same drain rather than in the next tick.
        self.drain_async_call_completions();
        self.expire_job_submit();
        self.drain_template_preparation();
        while let Ok(event) = self.asr_events.try_recv() {
            self.on_asr_event(event);
        }
        while let Ok(event) = self.vad_events.try_recv() {
            self.on_vad_event(event);
        }
        // Advisory identification joins an ASR final for this turn, if still valid.
        while let Ok(diagnostic) = self.gate_rx.try_recv() {
            self.on_identification_diagnostic(diagnostic);
        }
        self.expire_identification_wait();
        self.release_pipeline_if_idle();
        self.drain_managed_switch_boundary();
        self.flush_pending_llm_text();
        while self.llm_backlog.is_idle() {
            let Ok(event) = self.llm_events.try_recv() else {
                break;
            };
            self.on_llm_event(event);
            self.drain_speech_output();
            self.flush_pending_llm_text();
        }
    }

    pub fn send_control(
        &self,
        text: String,
    ) -> Result<(), mpsc::error::TrySendError<OutboundMessage>> {
        self.control_tx.try_send(OutboundMessage::Text(text))
    }

    pub(super) fn send_turn_control(
        &self,
        text: String,
    ) -> Result<(), mpsc::error::TrySendError<OutboundMessage>> {
        let Some(turn_id) = self.current_turn_id() else {
            return Err(mpsc::error::TrySendError::Closed(OutboundMessage::Text(
                text,
            )));
        };
        self.control_tx.try_send(OutboundMessage::TurnText {
            generation: self.generation,
            turn_id,
            text,
        })
    }

    fn drain_writer_events(&mut self, drain: OutcomeDrain) {
        while let Some(event) = self.writer.try_next(drain) {
            self.on_writer_event(event);
        }
    }

    pub(super) fn on_writer_event(&mut self, event: WriterEvent) {
        match event {
            WriterEvent::TurnClosed { turn_id, outcome } => {
                self.pipeline_writer_pending.remove(&turn_id);
                if self.current_turn_id() != Some(turn_id) {
                    return;
                }
                if let Some(delivery) = self.pending_delivery.take() {
                    if delivery.turn_id != turn_id {
                        self.pending_delivery = Some(delivery);
                        return;
                    }
                    if matches!(outcome, WriterTurnOutcome::Normal) {
                        // The Delivered Assistant Response, archived at the only boundary where it
                        // is final: the writer closed the turn normally.  This runs before the
                        // boundary actions below, so a switch this turn armed is still the pending
                        // one and the record keeps the Template the turn actually ran on.
                        if delivery.archives_as_assistant {
                            self.record_transcript(
                                HistoryRole::Assistant,
                                &delivery.assistant_text,
                                turn_id,
                            );
                        }
                        if matches!(
                            self.speech_origin,
                            SpeechOrigin::Llm | SpeechOrigin::ToolDirect
                        ) {
                            self.dialogue_history
                                .commit_assistant(turn_id, delivery.assistant_text);
                        }
                    }
                }
                let actions = self.pending_actions.take_for_turn(turn_id);
                self.tts_started = false;
                if self.turn_status_outcome != "failed"
                    || matches!(outcome, WriterTurnOutcome::Normal)
                {
                    self.turn_status_outcome = if matches!(outcome, WriterTurnOutcome::Normal) {
                        "completed"
                    } else {
                        "cancelled"
                    };
                }
                self.release_active_turn();
                if matches!(outcome, WriterTurnOutcome::Normal) {
                    if let Some(switch) = actions.switch_template_after_turn {
                        if let Some(prepared) = switch.prepared {
                            self.begin_managed_switch_boundary(prepared);
                        } else {
                            self.apply_template_switch(&switch.template_key);
                        }
                    }
                    if actions.close_after_turn.is_some() {
                        self.close_voice_session_normally(turn_id);
                        return;
                    }
                }
                self.complete_recognition();
            }
            WriterEvent::Failed { .. } => self.fail_closed(),
        }
    }

    pub async fn run(mut self, mut ingress: mpsc::Receiver<SessionEvent>) {
        let mut next_step = tokio::time::Instant::now();
        loop {
            // A step is due within the period this session's current state needs. A session that
            // just became busy pulls a distant quiescent step forward; one that stays busy is
            // stepped on a fixed cadence even while ingress keeps arriving.
            let latest = tokio::time::Instant::now() + self.step_period();
            next_step = next_step.min(latest);
            tokio::select! {
                _ = tokio::time::sleep_until(next_step) => {
                    self.step(std::time::Instant::now());
                    next_step = tokio::time::Instant::now() + QUIESCENT_STEP;
                }
                event = ingress.recv() => match event {
                    Some(SessionEvent::JobSubmitCompleted {session_id,turn_id,generation,tool_call_id,outcome}) => {
                        self.apply_reported_turn_outcomes();
                        self.complete_job_submit(session_id,turn_id,generation,tool_call_id,outcome);
                    }
                    Some(SessionEvent::DirectSpeech { request, reply }) => {
                        self.apply_reported_turn_outcomes();
                        if !reply.is_closed() {
                            let result = self.admit_direct_speech(request);
                            if reply.send(result).is_err() && result.is_ok() {
                                self.interrupt_active_turn();
                                self.complete_recognition();
                            }
                        }
                    }
                    Some(SessionEvent::ReminderControl { text }) => {
                        let _ = self.send_control(text);
                    }
                    Some(SessionEvent::ClientMessage(message)) => {
                        if self.speaker_security_revoked() {
                            self.begin_application_shutdown();
                            let _ = self.urgent_tx.send(OutboundMessage::Close(1008)).await;
                            break;
                        }
                        self.apply_reported_turn_outcomes();
                        self.on_client_message(message)
                    }
                    Some(SessionEvent::ClientAudio(payload)) => {
                        if self.speaker_security_revoked() {
                            self.begin_application_shutdown();
                            let _ = self.urgent_tx.send(OutboundMessage::Close(1008)).await;
                            break;
                        }
                        self.apply_reported_turn_outcomes();
                        self.on_binary(payload);
                    }
                    Some(SessionEvent::SecurityInvalidated) => {
                        self.begin_application_shutdown();
                        let _ = self.urgent_tx.send(OutboundMessage::Close(1008)).await;
                        break;
                    }
                    Some(SessionEvent::Shutdown) => {
                        self.begin_application_shutdown();
                        let _ = self.urgent_tx.send(OutboundMessage::Close(1001)).await;
                        break;
                    }
                    None => break,
                }
            }
        }
        self.phase = SessionPhase::Closed;
    }

    /// One deterministic pass over everything that completes out of band, in a fixed order:
    /// a capacity wait that may have been granted, then the reported outcomes and worker events
    /// (see `drain_provider_events` for their order), then paced speech output.
    fn step(&mut self, now: std::time::Instant) {
        self.poll_llm_start_wait(now);
        self.drain_reported_outcomes();
        // Pacing reads the clock again: the drains above may have taken time.
        self.drain_speech_output();
    }

    /// How soon the next [`Self::step`] must run.
    fn step_period(&self) -> std::time::Duration {
        if self.is_quiescent() {
            QUIESCENT_STEP
        } else {
            ACTIVE_STEP
        }
    }

    /// Nothing is in flight that completes without ingress: no turn, no capture, no worker
    /// cleanup, no pending LLM, delivery, tool or switch work. Whatever starts work arrives on
    /// ingress, which wakes the loop at once, so a quiescent session only steps to observe
    /// coarse expiries (Device MCP discovery) and a failed writer. Deliberately conservative:
    /// anything not listed here keeps the active cadence.
    fn is_quiescent(&self) -> bool {
        self.phase == SessionPhase::Ready
            && self.turn.is_none()
            && !self.vad.is_open()
            && self.asr_stream.is_none()
            && self.asr_cleanup_pending.is_empty()
            && self.llm_operation.is_none()
            && self.pending_llm_start.is_none()
            && self.llm_backlog.is_idle()
            && self.pending_audio.is_none()
            && self.pending_delivery.is_none()
            && !self.tts_started
            && self.tool_batch.is_none()
            && self.job_pending.is_none()
            && self.template_prepare.is_none()
            && self.managed_switch_boundary.is_none()
            && self.deferred_switch_ingress.is_empty()
            && self.pipeline_writer_pending.is_empty()
            && !self.listen_arm_pending
    }

    /// Applies the turn outcomes the writer has already reported, before new client intent is
    /// interpreted.
    ///
    /// The writer reports a turn's terminal outcome immediately after the client sees `tts:stop`,
    /// so a client is entitled to start the next turn at once. This restores the invariant that
    /// such an outcome is applied first: otherwise the next turn overtakes the boundary it is
    /// supposed to follow, drops its first audio frames, and lets a boundary action such as a
    /// Template switch land after the turn it belonged to.
    ///
    /// Scope is deliberately narrow, because barge-in ordering belongs to phase 5:
    /// - only already-reported `WriterEvent`s are drained, non-blockingly, from this session's own
    ///   writer mailbox — never ASR, VAD or LLM events, and never a wait;
    /// - select fairness, queue capacities, the barge-in policy and the audio-drop policy in
    ///   `on_binary` are untouched.
    ///
    /// The one visible consequence is timing: an `abort` or `listen` that arrives after a normal
    /// close is now applied after that close rather than racing it. The policy it then follows is
    /// the same one.
    fn apply_reported_turn_outcomes(&mut self) {
        self.drain_writer_events(OutcomeDrain::Always);
    }

    pub fn on_client_message(&mut self, message: ClientMessage) {
        if matches!(&message, ClientMessage::Listen { session_id, .. } | ClientMessage::Abort { session_id } if self.inbound_session_matches(session_id.as_deref()))
        {
            self.pipeline_request
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        if self.managed_switch_boundary.is_some() {
            if let ClientMessage::Listen { session_id, .. } = &message
                && self.inbound_session_matches(session_id.as_deref())
            {
                self.defer_switch_ingress(SessionEvent::ClientMessage(message));
                return;
            }
            if let ClientMessage::Abort { session_id } = &message
                && self.inbound_session_matches(session_id.as_deref())
            {
                self.deferred_switch_ingress.clear();
            }
        }
        match message {
            ClientMessage::Listen {
                session_id,
                command,
            } => {
                if self.inbound_session_matches(session_id.as_deref()) {
                    self.on_listen_command(command);
                }
            }
            ClientMessage::Abort { session_id } => {
                if self.inbound_session_matches(session_id.as_deref()) {
                    info!(
                        event = "client_abort_accepted",
                        phase = ?self.phase,
                        generation = self.generation,
                        "Client abort accepted"
                    );
                    self.abort_active_interaction();
                }
            }
            ClientMessage::Mcp {
                session_id,
                payload,
            } => {
                if self.inbound_session_matches(session_id.as_deref()) {
                    self.on_mcp_message(payload);
                }
            }
            ClientMessage::DirectSpeech {
                session_id,
                request_id,
                text,
            } => {
                if !self.inbound_session_matches(session_id.as_deref()) {
                    return;
                }
                let Some((device, enabled, sessions)) = self.client_direct_speech.clone() else {
                    self.reject_client_direct_speech(
                        &request_id,
                        crate::session::DirectSpeechError::UnsupportedFeature,
                    );
                    return;
                };
                if !enabled {
                    self.reject_client_direct_speech(
                        &request_id,
                        crate::session::DirectSpeechError::UnsupportedFeature,
                    );
                    return;
                }
                let request = crate::session::DirectSpeechRequest {
                    request_id: request_id.clone(),
                    text,
                    origin: crate::session::SpeechOrigin::ClientDirect,
                };
                let result = sessions
                    .admit_rate_limited_speech(device, || self.admit_direct_speech(request));
                if let Err(error) = result {
                    self.reject_client_direct_speech(&request_id, error);
                }
            }
            ClientMessage::Hello(_) | ClientMessage::Reminder { .. } | ClientMessage::Unknown => {}
        }
    }

    fn reject_client_direct_speech(
        &self,
        request_id: &str,
        error: crate::session::DirectSpeechError,
    ) {
        let frame = crate::protocol::downlink::TtsFrame::new(&self.session_id, "result")
            .with_direct(Some(crate::protocol::downlink::DirectSpeechSource {
                request_id,
                source: "client_direct",
                reminder: None,
            }))
            .with_outcome("rejected")
            .with_reason(error.code())
            .to_json();
        let _ = self.send_control(frame);
    }

    fn defer_switch_ingress(&mut self, event: SessionEvent) -> bool {
        if self.deferred_switch_ingress.len() >= self.switch_ingress_capacity {
            self.fail_closed();
            return false;
        }
        self.deferred_switch_ingress.push_back(event);
        true
    }
    pub(super) fn replay_switch_ingress(&mut self) {
        let queued = std::mem::take(&mut self.deferred_switch_ingress);
        for event in queued {
            if self.phase == SessionPhase::Closed {
                break;
            }
            match event {
                SessionEvent::ClientMessage(message) => self.on_client_message(message),
                SessionEvent::ClientAudio(payload) => {
                    self.on_binary(payload);
                }
                _ => unreachable!("only bounded client ingress is deferred"),
            }
        }
    }

    pub(super) fn inbound_session_matches(&self, session_id: Option<&str>) -> bool {
        matches!(session_id, None | Some("")) || session_id == Some(&self.session_id)
    }

    /// Security epoch recheck: a revoked Speaker/grant/policy/template snapshot never restores
    /// authority, even if a message raced ahead of the close.
    pub(super) fn speaker_security_revoked(&self) -> bool {
        self.speaker_observe
            .as_ref()
            .is_some_and(|observe| observe.security_cancelled())
    }
}

impl SessionActor {
    /// An interrupted turn never reaches its boundary, so nothing it armed is carried forward.
    pub(super) fn cancel_pending_actions_for_active_turn(&mut self) {
        let Some(turn_id) = self.current_turn_id() else {
            return;
        };
        let cancelled = self.pending_actions.take_for_turn(turn_id);
        if cancelled.is_empty() {
            return;
        }
        tracing::info!(
            event = "pending_session_action_cancelled",
            turn_id = turn_id.get(),
            "Pending session action cancelled by turn interruption"
        );
    }
}

impl SessionActor {
    pub fn on_binary(&mut self, payload: Vec<u8>) -> bool {
        if self.managed_switch_boundary.is_some() {
            if payload.len() > self.switch_max_frame_bytes {
                self.fail_closed();
                return false;
            }
            return self.defer_switch_ingress(SessionEvent::ClientAudio(payload));
        }
        let armed_vad_capture = self.vad.is_open()
            && !self.vad.reset_pending()
            && self.phase == SessionPhase::Speaking
            && self.acoustic_barge_in_allowed();
        if self.phase == SessionPhase::Listening || armed_vad_capture {
            match self.uplink_decoder.decode(&payload) {
                DecodeOutcome::Frame(frame) => {
                    let pcm = PcmF32Mono::from_uplink(&frame);
                    if matches!(
                        self.listening_mode,
                        Some(ListenMode::Auto | ListenMode::Realtime)
                    ) {
                        let Some((lease, cycle)) = self.vad.armed() else {
                            return false;
                        };
                        self.vad.retain(&pcm);
                        if self.auto_speech_active {
                            // Ticket 10: retain the utterance PCM for Observe only when scoring is on.
                            self.observe_retain(pcm.samples());
                        }
                        match self.vad_runtime.send(
                            lease,
                            VadCommand::Push {
                                cycle,
                                pcm: pcm.clone(),
                            },
                        ) {
                            Ok(()) => {}
                            Err(crate::workers::VadWorkerError::QueueFull) => {
                                self.fail_closed();
                                return false;
                            }
                            Err(_) => {
                                self.fail_closed();
                                return false;
                            }
                        }
                        if self.auto_speech_active && self.push_asr(pcm).is_err() {
                            self.cancel_asr();
                            // Recognition is terminally invalid once a Push was not admitted;
                            // wait for worker cleanup, but do not attempt Finish at SpeechEnd.
                            self.asr_stream = None;
                        }
                        self.accepted_binary_frames += 1;
                        return true;
                    }
                    if !self.manual_capture.push(frame.clone()) {
                        self.cancel_asr();
                        return false;
                    }
                    // Ticket 10: retain the utterance PCM for Observe only when scoring is on.
                    self.observe_retain(pcm.samples());
                    let Some((lease, _)) = self.asr_stream else {
                        self.phase = SessionPhase::Ready;
                        return false;
                    };
                    if self.asr_runtime.send(lease, AsrCommand::Push(pcm)).is_err() {
                        self.cancel_asr();
                        self.asr_stream = None;
                        self.manual_capture.abort();
                        self.phase = SessionPhase::Ready;
                        return false;
                    }
                    self.accepted_binary_frames += 1;
                    true
                }
                DecodeOutcome::Dropped(reason) => {
                    tracing::debug!(
                        event = "audio_frame_dropped",
                        ?reason,
                        "audio frame dropped"
                    );
                    false
                }
            }
        } else {
            false
        }
    }
}
