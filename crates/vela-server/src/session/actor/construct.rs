use super::*;

impl SessionActor {
    /// Builds the session [`SessionSpec`] describes and registers it on its worker runtimes.
    pub fn new(spec: SessionSpec) -> Result<Self, SessionOpenError> {
        let SessionSpec {
            session_id,
            lanes,
            writer,
            runtimes,
            features,
            admitted,
            limits,
            speech_output: speech_output_config,
            barge_in,
            tools,
            voice_admission_wait,
            pilot_admission,
            metrics,
            admission_gate,
            client_direct_speech,
            closes,
            transcript,
            speaker_observe,
            reminders,
        } = spec;
        // Re-checked at the seam that installs the prompt rather than trusting the resolver.
        if admitted.active.system_prompt.len() > crate::session::profile::MAX_TEMPLATE_PROMPT_BYTES
        {
            return Err(crate::session::prompt::PromptError::SystemPromptTooLarge.into());
        }
        let (writer, pipeline_writer_terminal) = match writer {
            Some(writer) => (
                WriterLink::socket(writer.events, writer.probe),
                Some(writer.terminal),
            ),
            None => (WriterLink::Loopback, None),
        };
        let mut speech_output = SpeechOutput::with_worker(
            runtimes.tts.provider(),
            std::sync::Arc::clone(&runtimes.tts),
            speech_output_config.clone(),
        )?;
        speech_output.set_voice_admission_wait(voice_admission_wait);
        let retention_capacity = auto_retention_capacity(
            runtimes.vad.runtime_config().command_capacity,
            runtimes.vad_segmenter_config.min_speech_samples,
            runtimes.pre_roll_samples,
        );
        let asr_events = runtimes.asr.register_session(&session_id);
        let vad_events = runtimes.vad.register_session(&session_id);
        let llm_events = runtimes
            .llm
            .register_session(&session_id, LLM_EVENT_CAPACITY);
        let (async_calls_tx, async_calls) = mpsc::channel(ASYNC_CALL_CAPACITY);
        let (gate_tx, gate_rx) = mpsc::unbounded_channel();
        let mut actor = Self {
            session_id,
            phase: SessionPhase::Ready,
            pilot_admission,
            pipeline_permit: None,
            pipeline_status: features.pipeline_status,
            turn_status: features.turn_status,
            error_tone: features.error_tone,
            tool_status: features.tool_status,
            turn_status_active: false,
            turn_status_outcome: "failed",
            pipeline_request: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            pipeline_writer_pending: HashSet::new(),
            pipeline_writer_terminal,
            accepted_binary_frames: 0,
            uplink_decoder: UplinkOpusDecoder::new()?,
            manual_capture: ManualCapture::new(limits.max_capture_frames)?,
            asr_runtime: runtimes.asr,
            asr_events,
            asr_stream: None,
            asr_cleanup_pending: HashSet::new(),
            vad_runtime: runtimes.vad,
            vad_events,
            vad: VadCapture::new(
                runtimes.vad_segmenter_config,
                retention_capacity,
                runtimes.pre_roll_samples,
            ),
            listening_mode: None,
            listen_arm_pending: false,
            auto_speech_active: false,
            auto_utterance_samples: 0,
            max_utterance_samples: limits.max_capture_frames * crate::audio::UPLINK_FRAME_SAMPLES,
            active_turn_limiter: runtimes.active_turn_limiter,
            generation: 0,
            next_turn_id: 1,
            next_operation_id: 1,
            turn: None,
            dialogue_history: DialogueHistory::new(limits.max_history_messages),
            llm_runtime: runtimes.llm,
            llm_events,
            llm_operation: None,
            pending_llm_start: None,
            voice_admission_wait,
            metrics,
            llm_backlog: LlmTextBacklog::default(),
            generated_response: String::new(),
            // Nothing has been generated yet, so no text can be the model's yet either.
            speech_origin: SpeechOrigin::Llm,
            direct_request_id: None,
            direct_metadata: features.direct_metadata,
            client_direct_speech,
            direct_session_closes: closes,
            tts_runtime: runtimes.tts,
            speech_output,
            tts_started: false,
            pending_delivery: None,
            pending_actions: PendingSessionActions::default(),
            control_tx: lanes.control,
            urgent_tx: lanes.urgent,
            shutdown_tx: lanes.shutdown,
            audio_tx: lanes.audio,
            generation_gate: lanes.generation_gate,
            writer,
            pending_audio: None,
            client_aec_asserted: features.client_aec,
            barge_in,
            mcp: tools.device_mcp,
            tool_catalog: crate::tools::catalog::SessionToolCatalog::default(),
            tool_batch: None,
            job_submit: tools.job_submit,
            job_mailbox: tools.job_mailbox.map(|mailbox| mailbox.downgrade()),
            job_pending: None,
            llm_messages: Vec::new(),
            llm_round: None,
            turn_latency: None,
            tool_rounds: ToolRoundState::new(limits.tool_rounds),
            async_calls_tx,
            async_calls,
            max_tool_result_chars: limits.max_tool_result_chars,
            template_prepare: None,
            managed_switch_boundary: None,
            managed_switch_started: None,
            deferred_switch_ingress: VecDeque::new(),
            switch_ingress_capacity: limits.switch_ingress_capacity,
            switch_max_frame_bytes: limits.switch_max_frame_bytes,
            profile: admitted.active,
            switch_catalog: admitted.switch_catalog,
            external_mcp: admitted.external_mcp,
            system_mcp: tools.system_mcp,
            reminder_tools: tools.reminder_tools,
            session_memory: tools.memory,
            session_wiki: tools.wiki,
            memory_receipt_turn: None,
            memory_call_turn: None,
            speech_output_config,
            transcript,
            speaker_observe,
            speaker_status: features.speaker_status,
            observe_pcm: Vec::new(),
            observe_in_flight: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            identification_text: None,
            identification_diagnostic: None,
            identification_deadline: None,
            identification_finished: false,
            speaker_context_for_turn: None,
            gate_tx,
            gate_rx,
            admission_gate,
            reminder_turn_wakeup: reminders.turn_wakeup,
            reminder_event_tx: reminders.events,
        };
        actor.rebuild_tool_catalog();
        Ok(actor)
    }

    pub fn profile_revision(&self) -> u64 {
        self.profile.revision
    }

    /// The External MCP catalog this session was admitted with.  Read-only by construction: there
    /// is no mutator, so nothing a `tools/call` does can change what this session may call.
    pub fn session_external_mcp(&self) -> &SessionExternalMcp {
        &self.external_mcp
    }

    pub fn start_mcp_discovery(&mut self) {
        self.begin_mcp_discovery();
    }

    /// Reports whether the current client/deployment/mode combination is eligible
    /// for the future acoustic barge-in path. Ticket 04 only establishes this
    /// policy; it deliberately does not interrupt an active turn yet.
    pub fn acoustic_barge_in_allowed(&self) -> bool {
        self.barge_in
            .allows(self.client_aec_asserted, self.listening_mode.clone())
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }
    pub fn phase(&self) -> SessionPhase {
        self.phase
    }
    pub fn accepted_binary_frames(&self) -> u64 {
        self.accepted_binary_frames
    }
    pub fn dialogue_history(&self) -> &[String] {
        self.dialogue_history.messages()
    }
}
