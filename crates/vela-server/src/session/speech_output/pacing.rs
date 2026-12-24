use super::*;

impl SpeechOutput {
    pub fn cancel(&mut self) {
        self.start_wait = None;
        self.admission_events.clear();
        if let Some(lease) = self.active_worker.take()
            && let Some(runtime) = &self.tts_runtime
        {
            let _ = runtime.cancel_and_detach(lease);
        }
        self.pending.clear();
        self.downlink_pipeline = CanonicalDownlinkPipeline::new(MAX_DOWNLINK_OPUS_PACKET_BYTES)
            .expect("canonical downlink pipeline was initialized previously");
        self.packets.clear();
        self.segment_packets.clear();
        self.packets_sent = 0;
        self.finish_input = false;
        self.started = false;
        self.playback_origin = None;
        self.audio_starved_at = None;
        self.playback_end_deadline = None;
        self.json_filter.reset();
        self.direct_text = false;
        self.segmenter.reset();
        self.pending_filtered_text.clear();
        self.finish_requested = false;
        self.held = false;
        self.held_error = None;
        self.held_start_refused = false;
        self.held_announcement = None;
        self.segments_finished = 0;
        if let (Some(runtime), Some(stream)) = (&self.tts_runtime, self.tts_stream.take()) {
            runtime.close_stream(stream);
            self.tts_stream = Some(runtime.begin_stream());
        }
    }

    pub(super) fn packet_send_deadline(&self) -> Option<Instant> {
        if self.packets_sent < PREBUFFER_PACKETS {
            return None;
        }
        let origin = self
            .playback_origin
            .expect("sent packets require playback origin");
        let paced_index = self.packets_sent + 1 - PREBUFFER_PACKETS;
        Some(
            origin
                + PACED_FRAME_DURATION * u32::try_from(paced_index).expect("packet index fits u32"),
        )
    }

    #[cfg(test)]
    pub fn poll(&mut self) -> Result<Option<SpeechOutputEvent>, SpeechOutputError> {
        self.poll_at(Instant::now())
    }

    pub(crate) fn poll_at(
        &mut self,
        now: Instant,
    ) -> Result<Option<SpeechOutputEvent>, SpeechOutputError> {
        if self.held {
            if self.held_error.is_none() {
                self.held_error = self.advance_synthesis(now).err();
            }
            return Ok(None);
        }
        if let Some(error) = self.held_error.take() {
            return Err(error);
        }
        if let Some(text) = self.held_announcement.take() {
            return Ok(Some(SpeechOutputEvent::SegmentReady { text }));
        }
        if let Some(event) = self.advance_synthesis(now)? {
            return Ok(Some(event));
        }
        // Capacity for the next segment is still being waited for.
        if self.start_wait.is_some() {
            return Ok(None);
        }
        self.poll_playback()
    }

    /// Moves synthesis one step: takes granted capacity, starts the next segment, reads the
    /// running worker. While held it goes no further than the first segment.
    fn advance_synthesis(
        &mut self,
        now: Instant,
    ) -> Result<Option<SpeechOutputEvent>, SpeechOutputError> {
        self.advance_filtered_text()?;
        if let Some(mut wait) = self.start_wait.take() {
            let outcome = match wait.poll(now) {
                TtsStreamStartPoll::Pending => {
                    self.start_wait = Some(wait);
                    return Ok(None);
                }
                TtsStreamStartPoll::Started(lease) => {
                    self.pending.pop_front();
                    self.active_worker = Some(lease);
                    VoiceAdmissionOutcome::Granted
                }
                TtsStreamStartPoll::Refused => VoiceAdmissionOutcome::Refused,
                // Capacity was granted, so this is a synthesis failure, not a Capacity Refusal.
                TtsStreamStartPoll::Failed => return Err(SpeechOutputError::Synthesis),
            };
            self.admission_events
                .push_back(VoiceAdmissionEvent::Finished {
                    outcome,
                    waited_ms: wait.waited_ms(now),
                });
            if outcome == VoiceAdmissionOutcome::Refused {
                if self.held {
                    self.held_start_refused = true;
                    return Ok(None);
                }
                return Err(SpeechOutputError::Synthesis);
            }
        }
        // Only one segment is synthesized at a time; packet pacing may overlap the next poll.
        if self.packets.len() < MAX_BUFFERED_PACKETS
            && !(self.held && (self.segments_finished > 0 || self.held_start_refused))
            && self.active_worker.is_none()
            && !self.pending.is_empty()
        {
            let segment = self.pending.front_mut().expect("checked non-empty");
            if !segment.announced {
                segment.announced = true;
                tracing::info!(
                    subsystem = "voice.tts",
                    event = "tts_segment_ready",
                    chars = segment.display_text.chars().count(),
                    "Speech segment ready"
                );
                let text = segment.display_text.clone();
                if !self.held {
                    return Ok(Some(SpeechOutputEvent::SegmentReady { text }));
                }
                self.held_announcement = Some(text);
            }
            self.synthesize_next(now)?;
        }
        // Complete-segment delivery must keep consuming PCM to observe progress and Finished. A
        // held segment is read to its end too, so its worker never waits for playback.
        if let Some(lease) = self.active_worker.filter(|_| {
            self.held
                || self.segment_packet_limit.is_some()
                || self.packets.len() < MAX_BUFFERED_PACKETS
        }) {
            let event = self
                .tts_runtime
                .as_ref()
                .expect("active TTS worker requires a runtime")
                .poll(lease)
                .map_err(|_| SpeechOutputError::Synthesis)?;
            match event {
                None => {}
                Some(TtsWorkerEvent::Pcm(pcm)) => self.push_provider_pcm(pcm)?,
                Some(TtsWorkerEvent::Finished) => {
                    self.active_worker = None;
                    self.finish_segment();
                }
                Some(
                    TtsWorkerEvent::Cancelled
                    | TtsWorkerEvent::Failed(_)
                    | TtsWorkerEvent::CleanupTimedOut,
                ) => {
                    self.active_worker = None;
                    return Err(SpeechOutputError::Synthesis);
                }
                Some(TtsWorkerEvent::TimedOut) => {
                    tracing::warn!(
                        subsystem = "voice.tts",
                        event = "tts_synthesis_timed_out",
                        outcome = "failure",
                        ?lease,
                        "TTS synthesis timed out"
                    );
                    self.active_worker = None;
                    // Actor failure stops polling this lease, so cleanup must continue at the
                    // runtime boundary and quarantine the slot if native acknowledgement stalls.
                    let _ = self
                        .tts_runtime
                        .as_ref()
                        .expect("active TTS worker requires a runtime")
                        .cancel_and_detach(lease);
                    return Err(SpeechOutputError::Synthesis);
                }
            }
        }
        Ok(None)
    }

    fn poll_playback(&mut self) -> Result<Option<SpeechOutputEvent>, SpeechOutputError> {
        if self.packets.is_empty()
            && self.finish_input
            && self.pending.is_empty()
            && self.active_worker.is_none()
        {
            self.flush_downlink_tail()?;
        }
        if self.packets.is_empty() {
            if self.finish_input
                && self.pending.is_empty()
                && self.active_worker.is_none()
                && self.started
                && self
                    .playback_end_deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
            {
                self.cancel();
                return Ok(Some(SpeechOutputEvent::Drained));
            }
            return Ok(None);
        }
        if !self.started {
            // A five-packet burst alone cannot cover the native decoder's next-chunk
            // latency. Start once the first segment is complete and long enough to cover that;
            // a long segment starts at the bounded audio high-water mark so the worker can
            // continue.
            if self.segment_packet_limit.is_none()
                && self.packets.len() < MAX_BUFFERED_PACKETS
                && (self.active_worker.is_some() || !self.pending.is_empty())
                && (self.segments_finished == 0 || self.packets.len() < MIN_START_PACKETS)
            {
                return Ok(None);
            }
            tracing::info!(
                subsystem = "voice.tts",
                event = "tts_initial_buffer_ready",
                buffered_packets = self.packets.len(),
                active_worker = self.active_worker.is_some(),
                "TTS initial buffer ready"
            );
            self.started = true;
            return Ok(Some(SpeechOutputEvent::Started));
        }
        if self
            .packet_send_deadline()
            .is_some_and(|deadline| Instant::now() < deadline)
        {
            return Ok(None);
        }
        let packet = self.packets.pop_front().expect("checked non-empty");
        let now = Instant::now();
        if let Some(starved_at) = self.audio_starved_at.take()
            && now.duration_since(starved_at) >= PACED_FRAME_DURATION
            && self.packets_sent + 1 >= PREBUFFER_PACKETS
        {
            let paced_index = self.packets_sent + 1 - PREBUFFER_PACKETS;
            self.playback_origin = now.checked_sub(
                PACED_FRAME_DURATION * u32::try_from(paced_index).expect("packet index fits u32"),
            );
            tracing::debug!(
                starved_ms = now.duration_since(starved_at).as_millis(),
                packet_seq = self.packets_sent + 1,
                "Downlink Opus pacing re-anchored after starvation"
            );
        }
        let origin = *self.playback_origin.get_or_insert(now);
        self.packets_sent += 1;
        let packet_count = u32::try_from(self.packets_sent).expect("packet count fits u32");
        let expected_end = origin + PACED_FRAME_DURATION * packet_count;
        self.playback_end_deadline = Some(expected_end.max(now + PACED_FRAME_DURATION));
        if self.packets.is_empty()
            && (self.active_worker.is_some() || !self.pending.is_empty() || !self.finish_input)
        {
            self.audio_starved_at = Some(now);
        }
        tracing::debug!(
            packet_seq = self.packets_sent,
            opus_queue = self.packets.len(),
            active_worker = self.active_worker.is_some(),
            "Downlink Opus packet ready for WebSocket"
        );
        Ok(Some(SpeechOutputEvent::AudioPacket(packet)))
    }
}
