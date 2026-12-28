use super::*;
use crate::protocol::downlink::{DirectSpeechSource, TranscriptFrame, TtsFrame};

#[cfg(test)]
#[path = "delivery_admission_wait_tests.rs"]
mod admission_wait_tests;

#[cfg(test)]
#[path = "delivery_cut_turn_tests.rs"]
mod cut_turn_tests;

impl SessionActor {
    /// Logs and records one admission event at the LLM or TTS seam (issue 06). Immediate grants
    /// are never reported; cancelled waits are dropped before they report anything (W4).
    fn record_voice_admission(
        &self,
        workload: VoiceAdmissionWorkload,
        event: VoiceAdmissionEvent,
        turn_id: Option<u64>,
        generation: u64,
    ) {
        let subsystem = workload.subsystem();
        let workload_label = workload.label();
        let (outcome, waited_ms) = match event {
            VoiceAdmissionEvent::Waiting => {
                info!(
                    subsystem,
                    event = "voice_admission_waiting",
                    workload = workload_label,
                    turn_id,
                    generation,
                    "Voice provider capacity wait started"
                );
                return;
            }
            VoiceAdmissionEvent::Finished { outcome, waited_ms } => (outcome, waited_ms),
        };
        match outcome {
            VoiceAdmissionOutcome::Granted => info!(
                subsystem,
                event = "voice_admission_granted",
                workload = workload_label,
                turn_id,
                generation,
                waited_ms,
                "Voice provider capacity wait completed"
            ),
            VoiceAdmissionOutcome::Refused => warn!(
                subsystem,
                event = "voice_admission_refused",
                workload = workload_label,
                turn_id,
                generation,
                waited_ms,
                "Voice provider capacity refused"
            ),
        }
        self.metrics
            .observe_voice_admission_wait(workload, outcome, waited_ms);
    }

    fn record_tts_admission_events(&mut self) {
        let turn_id = self.current_turn_id().map(|id| id.get());
        let events: Vec<_> = self.speech_output.take_admission_events().collect();
        for event in events {
            self.record_voice_admission(
                VoiceAdmissionWorkload::Tts,
                event,
                turn_id,
                self.generation,
            );
        }
    }

    pub(super) fn commit_user_text(&mut self, final_text: String) -> Option<String> {
        let text = final_text.trim();
        if text.is_empty() {
            return None;
        }
        let text = text.to_owned();
        let turn_id = self.current_turn_id()?;
        self.dialogue_history.commit_user(turn_id, text.clone());
        // The final accepted user text, archived after it was accepted for this turn.  An ASR
        // partial never reaches this seam, so it can never reach the archive either.
        self.record_transcript(HistoryRole::User, &text, turn_id);
        let payload = TranscriptFrame::stt(&self.session_id, &text).to_json();
        let _ = self.send_turn_control(payload);
        Some(text)
    }

    pub(super) fn begin_speech_delivery(&mut self, user_text: String) {
        let Some(turn_id) = self.current_turn_id() else {
            self.fail_closed();
            return;
        };
        let Some(history) = self.dialogue_history.messages_for_prompt(turn_id) else {
            self.terminalize_llm_failure();
            return;
        };
        debug_assert!(
            matches!(history.last(), Some(ChatMessage::User { content }) if content == &user_text)
        );
        // Compose the System message once per turn, after the ASR/Speaker join.
        // Never mutate the immutable admission profile or persist speaker metadata in history.
        let speaker = self.speaker_context_for_turn.take();
        let reminder_ctx = self.reminder_tools.as_ref().map(|rt| rt.turn_context());
        let memory_ctx = self
            .session_memory
            .as_ref()
            .map(|memory| memory.handle.current());
        let system = match crate::session::prompt::compose_turn_system(
            &self.profile.system_prompt,
            &crate::session::prompt::TurnPromptInputs {
                speaker: speaker.as_ref(),
                memory: memory_ctx.as_deref(),
                reminders: reminder_ctx.as_ref(),
            },
        ) {
            Ok(system) => system,
            Err(_) => {
                self.terminalize_turn_failure(TurnFailure::LlmRequestTooLarge);
                return;
            }
        };
        if let Some(context) = memory_ctx.as_deref() {
            self.observe_memory_context(turn_id, context, &system);
        }
        self.llm_messages = Vec::with_capacity(history.len() + 1);
        self.llm_messages
            .push(ChatMessage::System { content: system });
        self.llm_messages.extend(history);
        self.tool_rounds.begin_turn();
        self.start_llm_round(true);
    }

    pub(super) fn begin_tool_continuation(&mut self) {
        // Checked before the next round's request is sent, so a turn that has spent its whole tool
        // allowance starts no further round and therefore no further call.
        if self.tool_rounds.rounds >= self.tool_rounds.limits.max_rounds_per_turn {
            self.terminalize_tool_round(ToolRoundFailure::RoundLimitExceeded);
            return;
        }
        // The budget is checked here rather than per origin, so a turn that ran out of tool time
        // ends the same way whichever transport spent it.
        if self.tool_rounds.remaining().is_none() {
            self.terminalize_tool_round(ToolRoundFailure::ExecutionBudgetExceeded);
            return;
        }
        self.tool_rounds.rounds += 1;
        tracing::info!(
            event = "llm_tool_continuation_started",
            tool_round = self.tool_rounds.rounds,
            max_rounds_per_turn = self.tool_rounds.limits.max_rounds_per_turn,
            "LLM tool continuation started"
        );
        self.start_llm_round(true);
    }

    /// The `tts` frame for `state`, carrying direct-speech metadata when the client asked for it.
    fn tts_frame(&self, state: &'static str) -> TtsFrame<'_> {
        // `sentence_start` carried no metadata before client direct speech; only that origin adds
        // it, so Admin, Reminder and tool frames stay unchanged.
        let direct = (state != "sentence_start"
            || self.speech_origin == SpeechOrigin::ClientDirect)
            .then(|| self.direct_source())
            .flatten();
        TtsFrame::new(&self.session_id, state).with_direct(direct)
    }

    fn direct_source(&self) -> Option<DirectSpeechSource<'_>> {
        if !self.direct_metadata {
            return None;
        }
        let request_id = self.direct_request_id.as_deref()?;
        let reminder = match &self.speech_origin {
            SpeechOrigin::Reminder {
                reminder_id,
                attempt_id,
            } => Some((reminder_id.as_str(), attempt_id.as_str())),
            _ => None,
        };
        Some(DirectSpeechSource {
            request_id,
            source: speech_source(&self.speech_origin),
            reminder,
        })
    }

    /// Admits a client `direct_speech` request under the Device's shared speech cooldown, or
    /// answers it with a rejection frame tagged with its `request_id`.
    pub(super) fn admit_client_direct_speech(&mut self, request_id: String, text: String) {
        use crate::session::{DirectSpeechError, DirectSpeechRequest};
        let request = DirectSpeechRequest {
            request_id,
            text,
            origin: SpeechOrigin::ClientDirect,
        };
        let request_id = request.request_id.clone();
        let result = match &self.client_direct_speech {
            None => Err(DirectSpeechError::UnsupportedFeature),
            Some(config) => {
                let (device, sessions) = (config.device, std::sync::Arc::clone(&config.sessions));
                // Validate first so malformed text reports `invalid_text`, not `rate_limited`.
                crate::session::validate_direct_speech(&request).and_then(|()| {
                    sessions.admit_rate_limited_speech(device, || self.admit_direct_speech(request))
                })
            }
        };
        if let Err(error) = result {
            self.reject_client_direct_speech(&request_id, error);
        }
    }

    fn reject_client_direct_speech(
        &self,
        request_id: &str,
        error: crate::session::DirectSpeechError,
    ) {
        let frame = TtsFrame::new(&self.session_id, "result")
            .with_direct(Some(DirectSpeechSource {
                request_id,
                source: speech_source(&SpeechOrigin::ClientDirect),
                reminder: None,
            }))
            .with_outcome("rejected")
            .with_reason(error.code())
            .to_json();
        if self.send_control(frame).is_err() {
            tracing::warn!(
                event = "client_direct_speech_rejection_dropped",
                request_id,
                reason = error.code(),
                "control lane unavailable; client direct speech rejection not delivered"
            );
        }
    }

    pub(super) fn direct_speech_busy(&self) -> bool {
        self.turn.is_some()
            || self.template_prepare.is_some()
            || self.managed_switch_boundary.is_some()
            || !matches!(self.phase, SessionPhase::Ready | SessionPhase::Listening)
            || self.auto_speech_active
            || self.vad.reset_pending()
            || self.asr_stream.is_some()
            || self.listen_arm_pending
            || (self.phase == SessionPhase::Listening
                && matches!(self.listening_mode, Some(ListenMode::Manual)))
    }

    pub(super) fn admit_direct_speech(
        &mut self,
        request: crate::session::DirectSpeechRequest,
    ) -> Result<(), crate::session::DirectSpeechError> {
        use crate::session::DirectSpeechError;
        crate::session::validate_direct_speech(&request)?;
        if !self.admission_gate.is_open()
            || self.speaker_security_revoked()
            || self
                .direct_session_closes
                .iter()
                .any(CancellationToken::is_cancelled)
        {
            return Err(DirectSpeechError::ShuttingDown);
        }
        if !matches!(
            request.origin,
            SpeechOrigin::ClientDirect | SpeechOrigin::AdminDirect | SpeechOrigin::Reminder { .. }
        ) {
            return Err(DirectSpeechError::Unauthorized);
        }
        if self.direct_speech_busy() {
            return Err(DirectSpeechError::SessionBusy);
        }
        if self.tts_runtime.provider().adapter() == "unavailable" {
            return Err(DirectSpeechError::TtsUnavailable);
        }
        if self.pilot_admission.enabled() && self.pipeline_permit.is_none() {
            self.pipeline_permit = Some(
                self.pilot_admission
                    .try_voice()
                    .ok_or(DirectSpeechError::CapacityReached)?,
            );
        }
        if !self.advance_generation() {
            return Err(DirectSpeechError::ShuttingDown);
        }
        self.turn_latency = None;
        if self.begin_active_turn().is_none() {
            return Err(DirectSpeechError::CapacityReached);
        }
        self.turn_status_outcome = "cancelled";
        self.phase = SessionPhase::Processing;
        self.direct_request_id = Some(request.request_id);
        self.begin_direct_speech(request.text, request.origin);
        Ok(())
    }

    pub(super) fn begin_direct_tool_speech(&mut self, text: String) {
        tracing::info!(
            event = "mcp_direct_response_started",
            response_chars = text.chars().count(),
            "Starting direct MCP response speech without LLM continuation"
        );
        self.begin_direct_speech(text, SpeechOrigin::ToolDirect);
    }

    /// Caller admission owns the turn; every origin shares its worker, writer and cancellation.
    pub(super) fn begin_direct_speech(&mut self, text: String, origin: SpeechOrigin) {
        self.generated_response = text.clone();
        // Direct text is never a Delivered Assistant Response in the Persistent Transcript.
        self.speech_origin = origin;
        self.llm_backlog.hold(text);
        self.llm_backlog.finish_after_text();
        if self.speech_origin == SpeechOrigin::ToolDirect {
            self.flush_pending_llm_text();
        }
    }

    fn start_llm_round(&mut self, allow_tools: bool) {
        let Some(cancellation) = self.turn.as_ref().map(|turn| turn.cancellation.clone()) else {
            self.fail_closed();
            return;
        };
        let Some(identity) = self.next_worker_identity() else {
            self.fail_closed();
            return;
        };
        self.generated_response.clear();
        self.llm_backlog.clear();
        // Whatever this round produces comes from the model, whatever the previous turn's last
        // words were.
        self.speech_origin = SpeechOrigin::Llm;
        self.direct_request_id = None;
        let tools = if allow_tools {
            self.available_llm_tools()
        } else {
            Vec::new()
        };
        let tool_count = tools.len();
        let profile_source = match &self.profile.source {
            crate::session::ProfileSource::ServerDefault => "server_default",
            crate::session::ProfileSource::Template { .. } => "template",
        };
        // A tool that can change the final answer forces its whole round to be buffered
        // (ADR-0018), so the round's prose is never spoken before the tools have had their say.
        // The builtin tools are different: a normal no-tool response must retain
        // token-to-speech streaming merely because they are available.
        self.llm_round =
            (allow_tools && self.offers_answer_changing_tools()).then(LlmRoundBuffer::default);
        let request = crate::providers::llm::LlmRequest {
            messages: self.llm_messages.clone(),
            tools,

            generation: None,
            usage_source: crate::providers::llm::UsageSource::Voice,
        };
        if crate::session::prompt::llm_request_size_bytes(&request).is_err() {
            self.terminalize_turn_failure(TurnFailure::LlmRequestTooLarge);
            return;
        }
        let context = LlmStartContext {
            identity: identity.clone(),
            turn_id: self.current_turn_id().map(|id| id.get()),
            profile_source,
            system_prompt_bytes: self
                .llm_messages
                .first()
                .and_then(|message| match message {
                    ChatMessage::System { content } => Some(content.len()),
                    _ => None,
                })
                .unwrap_or(0),
            tool_count,
        };
        let now = Instant::now();
        // A zero bound keeps ADR-0009 fail-fast without creating an Admission Wait (W6).
        let deadline = now + self.voice_admission_wait.unwrap_or_default();
        match self
            .llm_runtime
            .start_or_wait(identity, request, cancellation, now, deadline)
        {
            LlmStart::Started(()) => self.record_llm_operation_started(context),
            LlmStart::Waiting(wait) => {
                self.record_llm_admission(&context, VoiceAdmissionEvent::Waiting);
                self.pending_llm_start = Some(PendingLlmStart { wait, context });
            }
            LlmStart::Refused => {
                self.record_llm_admission(
                    &context,
                    VoiceAdmissionEvent::Finished {
                        outcome: VoiceAdmissionOutcome::Refused,
                        waited_ms: 0,
                    },
                );
                self.record_llm_operation_start_failed(context);
            }
            LlmStart::Failed => self.record_llm_operation_start_failed(context),
        }
    }

    pub(super) fn poll_llm_start_wait(&mut self, now: Instant) {
        let Some(mut pending) = self.pending_llm_start.take() else {
            return;
        };
        if pending.context.identity.generation() != self.generation || self.turn.is_none() {
            return;
        }
        let outcome = match pending.wait.poll(now) {
            LlmStartPoll::Pending => {
                self.pending_llm_start = Some(pending);
                return;
            }
            LlmStartPoll::Started(()) => VoiceAdmissionOutcome::Granted,
            LlmStartPoll::Refused => VoiceAdmissionOutcome::Refused,
            // Capacity was granted but the runtime could not start: not a Capacity Refusal.
            LlmStartPoll::Failed => {
                return self.record_llm_operation_start_failed(pending.context);
            }
        };
        self.record_llm_admission(
            &pending.context,
            VoiceAdmissionEvent::Finished {
                outcome,
                waited_ms: pending.wait.waited_ms(now),
            },
        );
        match outcome {
            VoiceAdmissionOutcome::Granted => self.record_llm_operation_started(pending.context),
            VoiceAdmissionOutcome::Refused => {
                self.record_llm_operation_start_failed(pending.context)
            }
        }
    }

    fn record_llm_admission(&self, context: &LlmStartContext, event: VoiceAdmissionEvent) {
        self.record_voice_admission(
            VoiceAdmissionWorkload::Llm,
            event,
            context.turn_id,
            context.identity.generation(),
        );
    }

    fn record_llm_operation_started(&mut self, context: LlmStartContext) {
        let LlmStartContext {
            identity,
            turn_id,
            profile_source,
            system_prompt_bytes,
            tool_count,
        } = context;
        info!(
            subsystem = "voice.llm",
            event = "llm_operation_started",
            turn_id,
            operation_id = identity.stream(),
            generation = identity.generation(),
            profile_source,
            system_prompt_bytes,
            tool_count,
            "LLM operation started"
        );
        self.llm_operation = Some(identity);
    }

    fn record_llm_operation_start_failed(&mut self, context: LlmStartContext) {
        self.turn = None;
        warn!(
            subsystem = "voice.llm",
            event = "llm_operation_start_failed",
            outcome = "failure",
            turn_id = context.turn_id,
            operation_id = context.identity.stream(),
            generation = context.identity.generation(),
            "LLM operation could not start"
        );
        self.finish_failed_turn();
    }

    fn terminalize_llm_failure(&mut self) {
        self.llm_operation = None;
        self.llm_backlog.clear();
        self.speech_output.cancel();
        self.generated_response.clear();
        self.finish_failed_turn();
    }

    /// Ends a turn that has no answer. A physical Device has no screen text for the failure, so it
    /// plays a short tone in a turn of its own; the Web Assistant shows `turn_status` instead.
    fn finish_failed_turn_with(&mut self, tone: bool) {
        self.release_active_turn();
        if !tone || self.begin_active_turn().is_none() {
            self.complete_recognition();
            return;
        }
        self.speech_origin = SpeechOrigin::ErrorTone;
        self.turn_latency = None;
        self.phase = SessionPhase::Processing;
        if self
            .speech_output
            .play_pcm(crate::audio::error_tone())
            .is_err()
        {
            self.fail_speech_delivery();
        }
    }

    pub(super) fn finish_failed_turn(&mut self) {
        let tone = self.failure_needs_tone();
        self.finish_failed_turn_with(tone);
    }

    /// Only a turn the user spoke: a failed reminder or direct request reports to its caller.
    fn failure_needs_tone(&self) -> bool {
        self.error_tone
            && self.direct_request_id.is_none()
            // A tone that fails must not start another. The origin outlives the tone's own turn.
            && !(self.turn.is_some() && self.speech_origin == SpeechOrigin::ErrorTone)
            && self.managed_switch_boundary.is_none()
            && self.admission_gate.is_open()
    }

    pub(super) fn observe_turn_stage(&mut self, stage: SessionStage) {
        if let Some((speech_end, next)) = self.turn_latency
            && stage >= next
        {
            self.metrics.observe(stage, speech_end.elapsed());
            self.turn_latency = match stage {
                SessionStage::TurnAsrFinal => Some((speech_end, SessionStage::TurnLlmFirstText)),
                SessionStage::TurnLlmFirstText => Some((speech_end, SessionStage::TurnFirstPacket)),
                SessionStage::TurnFirstPacket => Some((speech_end, SessionStage::TurnFirstAudio)),
                _ => None,
            };
        }
    }

    /// Starts the first segment of a buffered round before the round is known to be the answer.
    /// It is neither shown nor played until the round ends without a tool call (ADR 0018).
    fn synthesize_buffered_round(&mut self) {
        let Some(round) = &mut self.llm_round else {
            return;
        };
        // An empty delta must not hold speech: only spoken text is cancelled by a tool call.
        if !round.calls.is_empty()
            || round.spoken == round.prose.len()
            || !self.speech_output.has_pending_capacity()
        {
            return;
        }
        self.speech_output.hold();
        let result = self.speech_output.push_delta(&round.prose[round.spoken..]);
        round.spoken = round.prose.len();
        if result.is_err() {
            self.fail_speech_delivery();
        }
    }

    pub(super) fn terminalize_turn_failure(&mut self, failure: TurnFailure) {
        warn!(
            event = "turn_terminalized",
            outcome = "failure",
            turn_id = self.current_turn_id().map(TurnId::get).unwrap_or(0),
            code = failure.code(),
            "conversational turn terminalized"
        );
        self.terminalize_llm_failure();
    }

    pub(super) fn on_llm_event(&mut self, event: LlmRuntimeEvent) {
        let identity = match &event {
            LlmRuntimeEvent::TextDelta { identity, .. }
            | LlmRuntimeEvent::ToolCall { identity, .. }
            | LlmRuntimeEvent::Finished { identity }
            | LlmRuntimeEvent::Failed { identity, .. }
            | LlmRuntimeEvent::Cancelled { identity } => identity,
        };
        if self.llm_operation.as_ref() != Some(identity)
            || self.turn.as_ref().is_none_or(|turn| {
                turn.generation != identity.generation() || turn.generation != self.generation
            })
        {
            return;
        }
        match event {
            LlmRuntimeEvent::TextDelta { text, .. } => {
                self.observe_turn_stage(SessionStage::TurnLlmFirstText);
                if let Some(round) = &mut self.llm_round {
                    round.prose.push_str(&text);
                    self.synthesize_buffered_round();
                    return;
                }
                self.generated_response.push_str(&text);
                self.llm_backlog.hold(text);
                self.flush_pending_llm_text();
            }
            LlmRuntimeEvent::Finished { .. } => {
                self.llm_operation = None;
                if let Some(round) = self.llm_round.take() {
                    if !round.calls.is_empty() {
                        self.start_tool_batch(round.calls);
                        return;
                    }
                    tracing::info!(
                        event = "llm_final_round_finished",
                        "LLM final no-tool round finished"
                    );
                    self.speech_output.release_hold();
                    self.llm_backlog
                        .hold(round.prose[round.spoken..].to_owned());
                    self.generated_response = round.prose;
                }
                info!(
                    subsystem = "voice.llm",
                    event = "llm_operation_completed",
                    outcome = "success",
                    turn_id = self.current_turn_id().map(TurnId::get).unwrap_or(0),
                    generation = self.generation,
                    response_chars = self.generated_response.chars().count(),
                    "LLM operation finished"
                );
                self.observe_memory_claim();
                self.llm_backlog.finish_after_text();
                self.flush_pending_llm_text();
            }
            LlmRuntimeEvent::ToolCall { call, .. } => {
                if self.llm_round.is_none()
                    && self.generated_response.is_empty()
                    && super::tools::is_builtin_tool_name(&call.name)
                {
                    self.llm_round = Some(LlmRoundBuffer::default());
                }
                let Some(round) = self.llm_round.as_mut() else {
                    self.fail_speech_delivery();
                    return;
                };
                round.calls.push(call);
                if std::mem::take(&mut round.spoken) > 0 {
                    self.speech_output.cancel();
                }
            }
            LlmRuntimeEvent::Failed { reason, .. } => {
                self.llm_operation = None;
                warn!(
                    event = "llm_operation_ended_without_deliverable",
                    reason = ?reason,
                    "LLM operation ended without a deliverable response"
                );
                self.fail_speech_delivery();
            }
            LlmRuntimeEvent::Cancelled { .. } => {
                self.llm_operation = None;
                warn!(
                    event = "llm_operation_ended_without_deliverable",
                    reason = "cancelled",
                    "LLM operation ended without a deliverable response"
                );
                self.fail_speech_delivery();
            }
        }
    }

    /// Moves held text into SpeechOutput as far as its capacity allows, and ends input once the
    /// model has finished; see [`LlmTextBacklog`].
    pub(super) fn flush_pending_llm_text(&mut self) {
        let mut sink = SpeechSink {
            output: &mut self.speech_output,
            direct: self.speech_origin != SpeechOrigin::Llm,
        };
        let finished = match self.llm_backlog.flush(&mut sink) {
            Ok(finished) => finished,
            Err(error) => {
                warn!(
                    subsystem = "voice.tts",
                    event = "speech_output_push_failed",
                    outcome = "failure",
                    ?error,
                    "LLM text could not enter speech output"
                );
                self.fail_speech_delivery();
                return;
            }
        };
        if !finished {
            return;
        }
        if self.generated_response.trim().is_empty() {
            warn!(
                subsystem = "voice.llm",
                event = "llm_empty_response",
                outcome = "failure",
                "LLM response has no deliverable text"
            );
            self.fail_speech_delivery();
        } else if let Err(error) = self.speech_output.finish_input() {
            warn!(
                subsystem = "voice.tts",
                event = "speech_output_finish_failed",
                outcome = "failure",
                ?error,
                "LLM response could not finish speech input"
            );
            self.fail_speech_delivery();
        }
    }

    pub(super) fn drain_speech_output(&mut self) {
        self.drain_speech_output_at(Instant::now());
    }

    pub(super) fn drain_speech_output_at(&mut self, now: Instant) {
        if !self.flush_pending_audio() {
            return;
        }
        loop {
            let polled = self.speech_output.poll_at(now);
            self.record_tts_admission_events();
            if self.speech_output.has_audio() {
                self.observe_turn_stage(SessionStage::TurnFirstPacket);
            }
            let event = match polled {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(error) => {
                    warn!(
                        subsystem = "voice.tts",
                        event = "tts_delivery_failed",
                        outcome = "failure",
                        ?error,
                        "TTS delivery failed"
                    );
                    self.fail_speech_delivery();
                    break;
                }
            };
            let step = match event {
                SpeechOutputEvent::SegmentReady { text } => self.on_segment_ready(&text),
                SpeechOutputEvent::Started => self.on_speech_started(),
                SpeechOutputEvent::AudioPacket(packet) => self.on_audio_packet(packet),
                SpeechOutputEvent::Drained => self.on_speech_drained(),
            };
            if step.is_break() {
                break;
            }
        }
    }

    /// The turn this delivery belongs to. A delivery event without one fails the delivery: there
    /// is nothing the writer could attribute it to.
    fn delivering_turn(&mut self) -> std::ops::ControlFlow<(), TurnId> {
        match self.current_turn_id() {
            Some(turn_id) => std::ops::ControlFlow::Continue(turn_id),
            None => {
                self.fail_speech_delivery();
                std::ops::ControlFlow::Break(())
            }
        }
    }

    /// One spoken segment of the model's answer, shown as `llm` text. Direct speech shows its text
    /// once, at `sentence_start`, instead.
    fn on_segment_ready(&mut self, text: &str) -> std::ops::ControlFlow<()> {
        if self.speech_origin != SpeechOrigin::Llm {
            return std::ops::ControlFlow::Continue(());
        }
        let payload = TranscriptFrame::llm(&self.session_id, text).to_json();
        if self.send_turn_control(payload).is_err() {
            warn!(
                subsystem = "voice.tts",
                event = "llm_segment_outbound_queue_full",
                outcome = "failure",
                "LLM segment control could not enter outbound queue"
            );
            self.fail_speech_delivery();
            return std::ops::ControlFlow::Break(());
        }
        std::ops::ControlFlow::Continue(())
    }

    /// Playback starts: from here the writer owns the turn's terminal outcome.
    fn on_speech_started(&mut self) -> std::ops::ControlFlow<()> {
        self.tts_started = true;
        self.phase = SessionPhase::Speaking;
        info!(
            subsystem = "voice.tts",
            event = "tts_delivery_started",
            turn_id = self.current_turn_id().map(TurnId::get).unwrap_or(0),
            generation = self.generation,
            "TTS delivery started"
        );
        let turn_id = self.delivering_turn()?;
        let payload = self.tts_frame("start").to_json();
        if self
            .control_tx
            .try_send(OutboundMessage::BeginTurn {
                generation: self.generation,
                turn_id,
                text: payload,
            })
            .is_err()
        {
            warn!(
                subsystem = "voice.tts",
                event = "tts_start_outbound_queue_full",
                outcome = "failure",
                "TTS start control could not enter outbound queue"
            );
            self.fail_speech_delivery();
            return std::ops::ControlFlow::Break(());
        }
        if !matches!(
            self.speech_origin,
            SpeechOrigin::Llm | SpeechOrigin::ErrorTone
        ) {
            let payload = self
                .tts_frame("sentence_start")
                .with_text(&self.generated_response)
                .to_json();
            if self.send_turn_control(payload).is_err() {
                self.fail_speech_delivery();
                return std::ops::ControlFlow::Break(());
            }
        }
        std::ops::ControlFlow::Continue(())
    }

    /// A full audio lane keeps the packet for the next drain instead of dropping it: a dropped
    /// packet is an audible gap.
    fn on_audio_packet(&mut self, packet: Vec<u8>) -> std::ops::ControlFlow<()> {
        let turn_id = self.delivering_turn()?;
        let message = OutboundMessage::Binary {
            generation: self.generation,
            turn_id,
            packet,
        };
        self.observe_turn_stage(SessionStage::TurnFirstAudio);
        match self.audio_tx.try_send(message) {
            Ok(()) => std::ops::ControlFlow::Continue(()),
            Err(mpsc::error::TrySendError::Full(message)) => {
                self.pending_audio = Some(message);
                std::ops::ControlFlow::Break(())
            }
            // A closed queue means the connection writer has already gone away; session teardown
            // owns the resulting close path.
            Err(mpsc::error::TrySendError::Closed(_)) => std::ops::ControlFlow::Break(()),
        }
    }

    /// The last packet is queued. `tts:stop` follows it, and the delivery waits for the writer's
    /// terminal outcome before it is committed. A stop that cannot be queued leaves the client's
    /// playback state unknowable, so the session fails closed.
    fn on_speech_drained(&mut self) -> std::ops::ControlFlow<()> {
        info!(
            subsystem = "voice.tts",
            event = "tts_delivery_drained",
            outcome = "success",
            turn_id = self.current_turn_id().map(TurnId::get).unwrap_or(0),
            generation = self.generation,
            "TTS delivery drained"
        );
        let turn_id = self.delivering_turn()?;
        let payload = self.tts_frame("stop").to_json();
        if self
            .control_tx
            .try_send(OutboundMessage::FinishTurn {
                turn_id,
                text: payload,
            })
            .is_err()
        {
            self.fail_closed();
            return std::ops::ControlFlow::Break(());
        }
        self.pending_delivery = Some(PendingDelivery {
            turn_id,
            assistant_text: std::mem::take(&mut self.generated_response),
            archives_as_assistant: self.speech_origin == SpeechOrigin::Llm,
        });
        if let Some(closed) = self.writer.closed_on_finish(turn_id) {
            self.on_writer_event(closed);
        }
        std::ops::ControlFlow::Break(())
    }

    pub(super) fn fail_speech_delivery(&mut self) {
        self.turn_status_outcome = "failed";
        let writer_owns_terminal_outcome = self.tts_started;
        let failed_generation = self.generation;
        let tone = self.failure_needs_tone();
        if !writer_owns_terminal_outcome {
            self.cancel_pending_actions_for_active_turn();
        }
        self.cancel_speech_delivery();
        self.cancel_llm();
        self.cancel_tool_turn();
        if !self.advance_generation() {
            return;
        }
        warn!(
            event = "speech_delivery_failed",
            failed_generation,
            next_generation = self.generation,
            "Speech delivery failed; generation advanced"
        );
        if !writer_owns_terminal_outcome {
            self.finish_failed_turn_with(tone);
        }
    }

    /// Cancels a Conversational Turn in its required order. The outbound gate is
    /// invalidated before producer cancellation, and releasing the Active Turn is
    /// idempotent through its permit ownership flag.
    ///
    /// The tool round is cancelled here rather than by each caller, because a turn that has been
    /// interrupted must not start another call whichever of these paths noticed — a barge-in, a
    /// shutdown and a fail-closed are the same event to the executor.
    pub(super) fn interrupt_active_turn(&mut self) {
        self.cancel_pending_actions_for_active_turn();
        self.cancel_speech_delivery();
        self.cancel_llm();
        self.cancel_tool_turn();
        self.cancel_asr();
    }

    pub(super) fn cancel_speech_delivery(&mut self) {
        // This is the outbound linearization point for the current Conversational Turn.
        // It must precede every producer cancellation, including cancellation before TTS starts:
        // `llm` or `tts:start` may already be waiting at the writer.
        self.generation_gate.invalidate(self.generation);
        // A turn without playback can be released below. Cancel its preparation token
        // before losing the turn owner, so a cold switch cannot continue building targets.
        if let Some(turn) = &self.turn {
            turn.cancellation.cancel();
        }
        self.llm_backlog.clear();
        self.speech_output.cancel();
        self.pending_audio = None;
        let playback_requested = self.tts_started;
        if playback_requested && let Some(turn_id) = self.current_turn_id() {
            self.pipeline_writer_pending.insert(turn_id);
            // Writer owns whether start crossed the wire. This merely prevents a recursive
            // urgent-admission failure from attempting the same abort command again.
            self.tts_started = false;
            let payload = self.tts_frame("stop").to_json();
            if self
                .urgent_tx
                .try_send(OutboundMessage::AbortTurn {
                    turn_id,
                    text: payload,
                })
                .is_err()
            {
                // Continuing playback without an admitted stop leaves the client state
                // unknowable. Tear the Voice Session down instead of silently retrying.
                self.fail_closed_after_urgent_stop_admission_failure();
            }
        }
        if !playback_requested {
            self.release_active_turn();
        }
    }

    /// Returns false while the writer is backpressured. Keeping exactly one pending packet
    /// bounds memory and, together with SpeechOutput's own queue, preserves packet order.
    pub(super) fn flush_pending_audio(&mut self) -> bool {
        let Some(message) = self.pending_audio.take() else {
            return true;
        };
        match self.audio_tx.try_send(message) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(message)) => {
                self.pending_audio = Some(message);
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    pub(super) fn cancel_asr(&mut self) {
        if let Some((lease, identity)) = self.asr_stream.take()
            && self.asr_runtime.send(lease, AsrCommand::Cancel).is_ok()
        {
            self.asr_cleanup_pending.insert(identity);
        }
    }

    pub(super) fn cancel_llm(&mut self) {
        self.pending_llm_start = None;
        if let Some(turn) = &self.turn {
            turn.cancellation.cancel();
        }
        if let Some(identity) = self.llm_operation.take() {
            self.llm_runtime.cancel(&identity);
        }
        self.generated_response.clear();
        // Writer owns the terminal result.  Keep the turn and its permit until it reports
        // TurnClosed, so global Active Turn capacity remains truthful while a stop is pending.
    }

    pub(super) fn release_active_turn(&mut self) {
        let mut terminal_admission_failed = false;
        if self.direct_metadata && self.direct_request_id.is_some() {
            if self.turn_status_outcome != "completed"
                && let SpeechOrigin::Reminder {
                    reminder_id,
                    attempt_id,
                } = &self.speech_origin
                && let Some(tx) = &self.reminder_event_tx
            {
                let _ = tx.try_send(crate::protocol::ReminderEvent::Failed {
                    reminder_id: reminder_id.clone(),
                    attempt_id: attempt_id.clone(),
                    reason: "playback_aborted".into(),
                });
            }
            let payload = self
                .tts_frame("result")
                .with_outcome(self.turn_status_outcome)
                .to_json();
            terminal_admission_failed = self
                .control_tx
                .try_send(OutboundMessage::Text(payload))
                .is_err();
        }
        self.direct_request_id = None;
        if self.turn.is_some() && self.turn_status_active {
            self.turn_status_active = false;
            self.emit_turn_status(self.turn_status_outcome, None);
        }
        if let Some(turn) = self.turn.take() {
            drop(turn.permit);
        }
        if terminal_admission_failed {
            self.fail_closed();
        }
    }

    pub(super) fn close_vad(&mut self) {
        if let Some(lease) = self.vad.lease() {
            let _ = self.vad_runtime.send(lease, VadCommand::Close);
        }
    }

    pub(super) fn push_asr(&mut self, pcm: PcmF32Mono) -> Result<(), ()> {
        let Some((lease, _)) = self.asr_stream else {
            return Err(());
        };
        self.asr_runtime
            .send(lease, AsrCommand::Push(pcm))
            .map_err(|_| ())
    }
}

/// SpeechOutput as the backlog's sink: model text is segmented for speech, direct text is not.
struct SpeechSink<'a> {
    output: &'a mut SpeechOutput,
    direct: bool,
}

impl super::llm_backlog::DeltaSink for SpeechSink<'_> {
    type Error = crate::session::speech_output::SpeechOutputError;

    fn has_capacity(&self) -> bool {
        self.output.has_pending_capacity()
    }

    fn push(&mut self, text: &str) -> Result<(), Self::Error> {
        if self.direct {
            self.output.push_direct_delta(text)
        } else {
            self.output.push_delta(text)
        }
    }
}

/// The wire `source` of a `tts` frame spoken for `origin`.
fn speech_source(origin: &SpeechOrigin) -> &'static str {
    match origin {
        SpeechOrigin::AdminDirect => "admin_direct",
        SpeechOrigin::ClientDirect => "client_direct",
        SpeechOrigin::Reminder { .. } => "reminder",
        SpeechOrigin::Llm | SpeechOrigin::ToolDirect | SpeechOrigin::ErrorTone => "tool_direct",
    }
}
