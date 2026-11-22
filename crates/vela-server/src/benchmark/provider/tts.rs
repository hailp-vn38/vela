use super::super::{
    error::BenchmarkErrorCategory,
    report::{TtsBenchmarkMode, TtsRunMetrics},
};
use crate::{
    audio::{CanonicalDownlinkPipeline, MAX_DOWNLINK_OPUS_PACKET_BYTES, PcmF32Mono},
    providers::{TtsError, TtsSelection, TtsSynthesisRequest, TtsWorker},
};
use std::{sync::atomic::AtomicBool, time::Instant};

pub(in crate::benchmark) fn run_once(
    worker: &mut dyn TtsWorker,
    binding: &TtsSelection,
    mode: TtsBenchmarkMode,
    text: &str,
) -> Result<TtsRunMetrics, BenchmarkErrorCategory> {
    let started = Instant::now();
    let mut chunks = 0;
    let mut samples = 0;
    let mut sample_rate = None;
    let mut first_pcm = None;
    let mut first_packet = None;
    let mut packets = 0;
    let mut bytes = 0;
    let mut callback_error = None;
    let mut pipeline = (mode == TtsBenchmarkMode::Delivery)
        .then(|| CanonicalDownlinkPipeline::new(MAX_DOWNLINK_OPUS_PACKET_BYTES))
        .transpose()
        .map_err(|_| BenchmarkErrorCategory::OpusInit)?;
    worker
        .synthesize(
            &TtsSynthesisRequest {
                text: text.into(),
                selection: binding.clone(),
            },
            &AtomicBool::new(false),
            &mut |pcm| {
                if invalid(&pcm) || sample_rate.is_some_and(|rate| rate != pcm.sample_rate_hz()) {
                    callback_error = Some(BenchmarkErrorCategory::InvalidPcm);
                    return Err(TtsError::Failed);
                }
                sample_rate = Some(pcm.sample_rate_hz());
                chunks += 1;
                samples += pcm.samples().len() as u64;
                first_pcm.get_or_insert_with(|| ms(started));
                if let Some(p) = &mut pipeline {
                    let ready = p.push_provider_pcm(pcm).map_err(|_| TtsError::Failed)?;
                    if !ready.is_empty() {
                        first_packet.get_or_insert_with(|| ms(started));
                        packets += ready.len() as u64;
                        bytes += ready.iter().map(|p| p.as_bytes().len() as u64).sum::<u64>();
                    }
                }
                Ok(())
            },
        )
        .map_err(|_| callback_error.unwrap_or(BenchmarkErrorCategory::Synthesis))?;
    let synthesis = ms(started);
    if chunks == 0 || samples == 0 {
        return Err(BenchmarkErrorCategory::InvalidPcm);
    }
    if let Some(p) = &mut pipeline {
        let ready = p.finish().map_err(|_| BenchmarkErrorCategory::OpusEncode)?;
        if !ready.is_empty() {
            first_packet.get_or_insert_with(|| ms(started));
            packets += ready.len() as u64;
            bytes += ready.iter().map(|p| p.as_bytes().len() as u64).sum::<u64>();
        }
        if packets == 0 {
            return Err(BenchmarkErrorCategory::OpusEncode);
        }
    }
    let total = ms(started);
    let duration =
        samples as f64 * 1000.0 / f64::from(sample_rate.expect("nonempty PCM validated"));
    Ok(TtsRunMetrics {
        mode,
        processing_ms: total,
        pcm_chunks: chunks,
        provider_samples: samples,
        provider_audio_duration_ms: duration,
        ttfa_ms: (mode == TtsBenchmarkMode::Provider).then(|| first_pcm.unwrap()),
        first_packet_ms: (mode == TtsBenchmarkMode::Delivery).then(|| first_packet.unwrap()),
        synthesis_with_delivery_ms: (mode == TtsBenchmarkMode::Delivery).then_some(synthesis),
        delivery_total_ms: (mode == TtsBenchmarkMode::Delivery).then_some(total),
        packet_count: (mode == TtsBenchmarkMode::Delivery).then_some(packets),
        opus_bytes: (mode == TtsBenchmarkMode::Delivery).then_some(bytes),
        delivery_audio_duration_ms: (mode == TtsBenchmarkMode::Delivery).then_some(packets * 60),
        rtf: total / duration,
    })
}
fn invalid(pcm: &PcmF32Mono) -> bool {
    !matches!(pcm.sample_rate_hz(), 24_000 | 48_000)
        || pcm.samples().is_empty()
        || pcm.samples().iter().any(|s| !s.is_finite())
}
fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}
