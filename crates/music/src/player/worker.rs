use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use rubato::{Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, WindowFunction};

use crate::innertube::resolve::Codec;

use super::{PCM_RATE, PcmIn, buffer::Reader, decode, output::PcmIn as RingInput};

const INPUT_FRAMES: usize = 1024;

#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    reader: Reader,
    codec: Codec,
    segments: Vec<Duration>,
    at: Duration,
    duration: Option<Duration>,
    loudness_db: Option<f32>,
    mut input: PcmIn,
    cancel: Arc<AtomicBool>,
    on_done: impl FnOnce(Result<(), String>) + Send + 'static,
) -> thread::JoinHandle<RingInput> {
    thread::Builder::new()
        .name("music-decode".into())
        .spawn(move || {
            let result = decode_to_ring(
                reader,
                codec,
                &segments,
                at,
                duration,
                loudness_db,
                &mut input,
                &cancel,
            );
            on_done(result);
            input
        })
        .expect("could not start music decoder thread")
}

#[allow(clippy::too_many_arguments)]
fn decode_to_ring(
    reader: Reader,
    codec: Codec,
    segments: &[Duration],
    at: Duration,
    duration: Option<Duration>,
    loudness_db: Option<f32>,
    input: &mut PcmIn,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut decoder = decode::open(reader, codec, segments).map_err(|error| error.to_string())?;
    if !at.is_zero() {
        decoder.seek(at).map_err(|error| error.to_string())?;
    }
    let rate = decoder.rate();
    let channels = usize::from(decoder.channels()).max(1);
    let gain = loudness_db
        .filter(|db| *db > 0.0)
        .map(|db| 10.0_f32.powf(-db / 20.0))
        .unwrap_or(1.0)
        .min(1.0);
    let expected_frames = duration.map(|duration| {
        duration
            .saturating_sub(at)
            .as_secs_f64()
            .mul_add(PCM_RATE as f64, 0.5) as usize
    });
    let mut resampler = if rate == PCM_RATE {
        None
    } else {
        Some(
            Async::<f32>::new_sinc(
                PCM_RATE as f64 / f64::from(rate),
                2.0,
                &SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2),
                INPUT_FRAMES,
                1,
                FixedAsync::Input,
            )
            .map_err(|error| error.to_string())?,
        )
    };
    let mut mono = Vec::with_capacity(INPUT_FRAMES);
    let mut pushed = 0usize;
    while let Some(decoded) = decoder.next() {
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        for frame in decoded.chunks_exact(channels) {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
            if mono.len() == INPUT_FRAMES {
                let output = process(&mut resampler, &mono, None)?;
                pushed += emit(&output, input, cancel, gain, expected_frames, pushed)?;
                mono.clear();
            }
        }
    }
    if !mono.is_empty() {
        let mut padded = vec![0.0; INPUT_FRAMES];
        padded[..mono.len()].copy_from_slice(&mono);
        let output = process(&mut resampler, &padded, Some(mono.len()))?;
        pushed += emit(&output, input, cancel, gain, expected_frames, pushed)?;
    }
    if let Some(expected) = expected_frames {
        while pushed < expected && !cancel.load(Ordering::Acquire) {
            if input.push(0.0).is_ok() {
                pushed += 1;
            } else {
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
    Ok(())
}

fn process(
    resampler: &mut Option<Async<f32>>,
    chunk: &[f32],
    partial_len: Option<usize>,
) -> Result<Vec<f32>, String> {
    let Some(resampler) = resampler else {
        return Ok(chunk[..partial_len.unwrap_or(chunk.len())].to_vec());
    };
    let adapter =
        rubato::audioadapter_buffers::direct::InterleavedSlice::new(chunk, 1, chunk.len())
            .map_err(|error| error.to_string())?;
    let indexing = Indexing {
        partial_len,
        ..Indexing::default()
    };
    resampler
        .process(&adapter, Some(&indexing))
        .map(|output| output.take_data())
        .map_err(|error| error.to_string())
}

fn emit(
    samples: &[f32],
    input: &mut PcmIn,
    cancel: &AtomicBool,
    gain: f32,
    expected: Option<usize>,
    already_pushed: usize,
) -> Result<usize, String> {
    let limit = expected
        .unwrap_or(usize::MAX)
        .saturating_sub(already_pushed)
        .min(samples.len());
    let mut pushed = 0;
    for sample in &samples[..limit] {
        while input.push(*sample * gain).is_err() {
            if cancel.load(Ordering::Acquire) {
                return Ok(pushed);
            }
            thread::sleep(Duration::from_millis(1));
        }
        pushed += 1;
        if cancel.load(Ordering::Acquire) {
            return Ok(pushed);
        }
    }
    Ok(pushed)
}
