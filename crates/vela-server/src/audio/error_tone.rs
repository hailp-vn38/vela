use super::PcmF32Mono;

const SAMPLE_RATE_HZ: u32 = 24_000;
/// Two falling notes: frequency in Hz, then length in samples.
const NOTES: [(f32, usize); 2] = [(523.0, 3_600), (349.0, 5_280)];
const FADE_SAMPLES: usize = 480;
const AMPLITUDE: f32 = 0.25;

/// Generated rather than spoken, so it still plays when the TTS provider is what failed.
pub(crate) fn error_tone() -> PcmF32Mono {
    let samples = NOTES.iter().flat_map(|&(frequency, length)| {
        (0..length).map(move |index| {
            let edge = index.min(length - 1 - index).min(FADE_SAMPLES) as f32;
            let phase = std::f32::consts::TAU * frequency * index as f32 / SAMPLE_RATE_HZ as f32;
            phase.sin() * AMPLITUDE * edge / FADE_SAMPLES as f32
        })
    });
    PcmF32Mono::new(samples.collect(), SAMPLE_RATE_HZ)
}
