use std::time::{Duration, Instant};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct TrackId(pub String);

impl From<&str> for TrackId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for TrackId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchKind {
    Songs,
    Albums,
    Playlists,
    Artists,
    All,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Album(String),
    Playlist(String),
    Artist(String),
    Home,
    Charts,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration: Option<Duration>,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Item {
    Track(Track),
    Album(Card),
    Playlist(Card),
    Artist(Card),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub title: String,
    pub items: Vec<Item>,
    pub continuation: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MusicCommand {
    Play {
        generation: u64,
        track: TrackId,
        at: Duration,
    },
    Preload {
        track: TrackId,
    },
    Pause,
    Resume,
    Seek(Duration),
    Stop,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MusicEvent {
    Started {
        generation: u64,
        duration: Duration,
    },
    Buffering {
        generation: u64,
        on: bool,
    },
    Ended {
        generation: u64,
    },
    Failed {
        generation: u64,
        reason: PlayFailure,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PlayFailure {
    NotPlayable(String),
    NeedsAccount,
    /// YouTube từ chối phục vụ lúc này (HTTP 403).
    Forbidden,
    Network,
    NoOutput,
}

/// Playback position at `at`; callers extrapolate while `playing` is true.
#[derive(Clone, Debug)]
pub struct PlaybackClock {
    pub generation: u64,
    pub position: Duration,
    pub at: Instant,
    pub playing: bool,
}
