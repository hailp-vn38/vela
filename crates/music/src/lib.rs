mod catalog;
#[cfg(feature = "player")]
mod cover;
mod error;
#[cfg(feature = "player")]
mod explore;
mod innertube;
#[cfg(feature = "player")]
mod lyrics;
#[cfg(feature = "player")]
mod player;
mod types;

#[cfg(test)]
#[allow(dead_code, clippy::duplicate_mod)]
#[path = "player/buffer/tests/support.rs"]
mod test_support;

pub use catalog::Catalog;
pub use error::CatalogError;
pub use types::{
    Card, Item, MusicCommand, MusicEvent, Page, PlayFailure, PlaybackClock, SearchKind, Target,
    Track, TrackId,
};

#[cfg(feature = "player")]
pub use cover::{fetch_cover, fetch_square};
#[cfg(feature = "player")]
pub use explore::{Explore, Sleeve, explore, tracks};
#[cfg(feature = "player")]
pub use lyrics::{LyricLine, Lyrics, lyrics};
#[cfg(feature = "player")]
pub use player::{MusicIo, PCM_RATE, PcmOut, disabled, spawn};

#[cfg(feature = "player")]
pub mod pcm {
    pub use crate::player::{PcmIn, PcmOut};

    /// Creates a lock-free mono PCM ring. Capacity is measured in samples.
    pub fn ring(capacity: usize) -> (PcmIn, PcmOut) {
        crate::player::ring(capacity)
    }
}
