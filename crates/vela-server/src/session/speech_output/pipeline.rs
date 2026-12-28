use super::*;

impl SpeechOutput {
    pub(super) fn enqueue(&mut self, text: String) -> Result<(), SpeechOutputError> {
        let display_text = text.trim().to_owned();
        let tts_text = if self.direct_text {
            display_text.clone()
        } else {
            sanitize_tts_text(&display_text)
        };
        if display_text.is_empty() || tts_text.is_empty() {
            return Ok(());
        }
        // This is the semantic bound for text awaiting synthesis. Audio has its own bounded
        // transport queue, so a long valid segment must not consume future segment capacity.
        if self.pending.len() >= self.max_pending {
            tracing::warn!(
                subsystem = "voice.tts",
                event = "tts_segment_queue_full",
                outcome = "failure",
                pending_segments = self.pending.len(),
                max_pending = self.max_pending,
                "Speech segment queue reached capacity"
            );
            return Err(SpeechOutputError::Backpressure);
        }
        self.pending.push_back(SpeechSegment {
            display_text,
            tts_text,
            announced: false,
        });
        Ok(())
    }

    pub(super) fn synthesize_next(&mut self, now: Instant) -> Result<(), SpeechOutputError> {
        let Some(segment) = self.pending.front() else {
            return Ok(());
        };
        let text = segment.tts_text.clone();
        if let Some(runtime) = &self.tts_runtime {
            let stream = self.tts_stream.expect("TTS worker requires a stream");
            tracing::info!(
                subsystem = "voice.tts",
                event = "tts_segment_submitted",
                ?stream,
                "TTS segment submission requested"
            );
            match runtime.start_in_stream_or_wait(
                stream,
                text,
                now,
                now + self.voice_admission_wait,
            ) {
                TtsStreamStart::Started(lease) => {
                    self.pending.pop_front();
                    self.active_worker = Some(lease);
                }
                TtsStreamStart::Waiting(wait) => {
                    self.start_wait = Some(wait);
                    self.admission_events
                        .push_back(VoiceAdmissionEvent::Waiting);
                }
                TtsStreamStart::Refused => {
                    self.admission_events
                        .push_back(VoiceAdmissionEvent::Finished {
                            outcome: VoiceAdmissionOutcome::Refused,
                            waited_ms: 0,
                        });
                    if self.held {
                        self.held_start_refused = true;
                        return Ok(());
                    }
                    return Err(SpeechOutputError::Synthesis);
                }
                TtsStreamStart::Failed => return Err(SpeechOutputError::Synthesis),
            }
            return Ok(());
        }
        self.pending.pop_front();
        tracing::info!(
            subsystem = "voice.tts",
            event = "tts_synthesis_started",
            chars = text.chars().count(),
            delivery = "direct",
            "TTS synthesis input"
        );
        let mut worker = self
            .tts
            .open_worker()
            .map_err(|_| SpeechOutputError::Synthesis)?;
        let mut samples = Vec::new();
        let mut sample_rate = None;
        worker
            .synthesize(
                &crate::providers::TtsSynthesisRequest {
                    text,
                    selection: crate::providers::TtsSelection::Default,
                },
                &std::sync::atomic::AtomicBool::new(false),
                &mut |pcm| {
                    if sample_rate.is_some_and(|rate| rate != pcm.sample_rate_hz()) {
                        return Err(crate::providers::TtsError::Failed);
                    }
                    sample_rate = Some(pcm.sample_rate_hz());
                    samples.extend_from_slice(pcm.samples());
                    Ok(())
                },
            )
            .map_err(|_| SpeechOutputError::Synthesis)?;
        let pcm = PcmF32Mono::new(samples, sample_rate.ok_or(SpeechOutputError::Synthesis)?);
        self.push_provider_pcm(pcm)?;
        self.finish_segment();
        Ok(())
    }

    pub(super) fn push_provider_pcm(&mut self, pcm: PcmF32Mono) -> Result<(), SpeechOutputError> {
        let packets = self
            .downlink_pipeline
            .push_provider_pcm(pcm)
            .map_err(|_| SpeechOutputError::Synthesis)?;
        if self
            .segment_packet_limit
            .is_some_and(|limit| self.segment_packets.len() + packets.len() > limit)
        {
            return Err(SpeechOutputError::Backpressure);
        }
        for packet in packets {
            if !self.started && self.packets.is_empty() && self.segment_packets.is_empty() {
                tracing::info!(
                    subsystem = "voice.tts",
                    event = "tts_first_packet_ready",
                    packet_bytes = packet.as_bytes().len(),
                    "First downlink Opus packet ready"
                );
            }
            if self.segment_packet_limit.is_some() {
                self.segment_packets.push_back(packet.as_bytes().to_vec());
            } else {
                self.packets.push_back(packet.as_bytes().to_vec());
            }
        }
        tracing::debug!(
            buffered_packets = self.packets.len(),
            staged_packets = self.segment_packets.len(),
            buffered_ms = (self.packets.len() + self.segment_packets.len())
                * PACED_FRAME_DURATION.as_millis() as usize,
            "TTS Opus buffer"
        );
        Ok(())
    }

    pub(super) fn finish_segment(&mut self) {
        self.packets.append(&mut self.segment_packets);
        self.segments_finished += 1;
    }

    pub(super) fn flush_downlink_tail(&mut self) -> Result<(), SpeechOutputError> {
        for packet in self
            .downlink_pipeline
            .finish()
            .map_err(|_| SpeechOutputError::Synthesis)?
        {
            self.packets.push_back(packet.as_bytes().to_vec());
        }
        Ok(())
    }
}
