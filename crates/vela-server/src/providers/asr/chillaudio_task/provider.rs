use std::{io::Cursor, time::Duration};

use crate::{
    audio::PcmF32Mono,
    providers::{
        AsrError, AsrEvent, AsrProvider, AsrResult, AsrSession, AsrTimedSegment,
        chillaudio_task::{TaskClient, TaskError},
    },
};

const SAMPLE_RATE: u32 = 16_000;
/// Bounds one upload, create and poll round trip.
const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct ChillAudioTaskAsrProvider {
    pub(super) language: String,
    pub(super) max_buffered_samples: usize,
}

impl AsrProvider for ChillAudioTaskAsrProvider {
    fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|error| AsrError::Failed(format!("ChillAudio Task ASR runtime: {error}")))?;
        let client = TaskClient::new(TIMEOUT)
            .map_err(|_| AsrError::Failed("ChillAudio Task ASR client failed to start".into()))?;
        Ok(Box::new(ChillAudioTaskAsrSession {
            runtime,
            client,
            language: self.language.clone(),
            max_buffered_samples: self.max_buffered_samples,
            samples: Vec::new(),
            cancelled: false,
        }))
    }

    fn adapter(&self) -> &'static str {
        "chillaudio_task_asr"
    }
}

struct ChillAudioTaskAsrSession {
    runtime: tokio::runtime::Runtime,
    client: TaskClient,
    language: String,
    max_buffered_samples: usize,
    samples: Vec<f32>,
    cancelled: bool,
}

impl AsrSession for ChillAudioTaskAsrSession {
    fn push_pcm(&mut self, pcm: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        if self.cancelled {
            return Err(AsrError::Utterance(
                "ChillAudio Task ASR session is cancelled".into(),
            ));
        }
        if pcm.sample_rate_hz() != SAMPLE_RATE {
            return Err(AsrError::Failed(
                "ChillAudio Task ASR requires canonical 16 kHz PCM".into(),
            ));
        }
        if self.samples.len().saturating_add(pcm.samples().len()) > self.max_buffered_samples {
            return Err(AsrError::Utterance(
                "ChillAudio Task ASR utterance exceeds the configured canonical audio limit".into(),
            ));
        }
        self.samples.extend_from_slice(pcm.samples());
        Ok(Vec::new())
    }

    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        if self.cancelled {
            return Err(AsrError::Utterance(
                "ChillAudio Task ASR session is cancelled".into(),
            ));
        }
        let samples = std::mem::take(&mut self.samples);
        if samples.is_empty() {
            return Ok(AsrResult::new(""));
        }
        let duration_ms = samples.len() as u64 * 1_000 / u64::from(SAMPLE_RATE);
        let wav = encode_wav(&samples)?;
        let utterances = self
            .runtime
            .block_on(self.client.transcribe(wav, duration_ms, &self.language))
            .map_err(|error| {
                AsrError::Utterance(format!(
                    "ChillAudio Task ASR {}",
                    match error {
                        TaskError::Connection => "connection failed",
                        TaskError::Rejected => "task was rejected",
                        TaskError::InvalidResponse => "response is invalid",
                        TaskError::Timeout => "timed out",
                        TaskError::Cancelled => "was cancelled",
                    }
                ))
            })?;
        let text = utterances
            .iter()
            .map(|utterance| utterance.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let segments = utterances
            .into_iter()
            .map(|utterance| AsrTimedSegment {
                start_ms: utterance.start_ms,
                end_ms: utterance.end_ms,
                text: utterance.text,
            })
            .collect();
        Ok(AsrResult::with_segments(text, segments))
    }

    /// Warming up would send a real request, so an unreachable service would block the load.
    fn needs_warmup(&self) -> bool {
        false
    }

    fn reset(&mut self) -> Result<(), AsrError> {
        self.samples.clear();
        self.cancelled = false;
        Ok(())
    }

    fn cancel(&mut self) {
        self.cancelled = true;
        self.samples.clear();
    }
}

/// 16-bit mono WAV, the smallest lossless container the upload service accepts.
fn encode_wav(samples: &[f32]) -> Result<Vec<u8>, AsrError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut buffer = Cursor::new(Vec::new());
    let failed = |_| AsrError::Failed("ChillAudio Task ASR could not encode WAV".into());
    let mut writer = hound::WavWriter::new(&mut buffer, spec).map_err(failed)?;
    for sample in samples {
        writer
            .write_sample((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
            .map_err(failed)?;
    }
    writer.finalize().map_err(failed)?;
    Ok(buffer.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider() -> ChillAudioTaskAsrProvider {
        ChillAudioTaskAsrProvider {
            language: "vi-VN".into(),
            max_buffered_samples: 16_000,
        }
    }

    #[test]
    fn empty_utterance_finishes_without_a_request() {
        let mut session = provider().open().unwrap();
        assert_eq!(session.finish().unwrap().text(), "");
    }

    #[test]
    fn rejects_non_canonical_rate_and_overlong_audio() {
        let mut session = provider().open().unwrap();
        assert!(
            session
                .push_pcm(&PcmF32Mono::new(vec![0.0; 10], 8_000))
                .is_err()
        );
        assert!(
            session
                .push_pcm(&PcmF32Mono::new(vec![0.0; 16_001], 16_000))
                .is_err()
        );
    }

    #[test]
    fn wav_holds_one_sample_per_pcm_sample() {
        let wav = encode_wav(&[0.0, 0.5, -1.0]).unwrap();
        let reader = hound::WavReader::new(Cursor::new(wav)).unwrap();
        assert_eq!(reader.spec().sample_rate, SAMPLE_RATE);
        assert_eq!(reader.len(), 3);
    }

    /// Recognizes the repository's 16 kHz benchmark clip five times through the live service.
    #[test]
    #[ignore = "calls the live ChillAudio task service"]
    fn live_recognizes_benchmark_clip() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/performance_tester/assets/asr/example-16k-mono-aligned.wav"
        );
        let mut reader = hound::WavReader::open(path).unwrap();
        assert_eq!(reader.spec().sample_rate, SAMPLE_RATE);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / f32::from(i16::MAX))
            .collect();
        let provider = ChillAudioTaskAsrProvider {
            language: "vi-VN".into(),
            max_buffered_samples: samples.len(),
        };
        let mut session = provider.open().unwrap();
        for _ in 0..5 {
            session
                .push_pcm(&PcmF32Mono::new(samples.clone(), SAMPLE_RATE))
                .unwrap();
            let started = std::time::Instant::now();
            let result = session.finish().unwrap();
            eprintln!("asr {:?}: {:?}", started.elapsed(), result.text());
            assert!(!result.text().is_empty());
        }
    }
}
