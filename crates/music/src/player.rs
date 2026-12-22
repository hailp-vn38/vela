mod buffer;
mod decode;
mod output;
mod playback;
mod runtime;
mod worker;

pub(crate) use output::AudioState;
pub use output::{PcmIn, PcmOut};
pub const PCM_RATE: u32 = output::PCM_RATE;
pub use runtime::{MusicIo, disabled, spawn};

pub(crate) fn ring(capacity: usize) -> (PcmIn, PcmOut) {
    output::ring_with_state(capacity, std::sync::Arc::new(AudioState::new()))
}

#[cfg(test)]
#[path = "player_tests/mod.rs"]
mod tests;
