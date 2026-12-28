use std::{
    sync::{Arc, atomic::AtomicBool},
    thread::JoinHandle,
    time::Duration,
};

use crate::{
    Track, TrackId,
    innertube::resolve::{Mode, ResolveError, Resolved},
};

use super::super::super::{PcmIn, buffer::Buffer, playback::Prepared};

pub(super) enum Message {
    Resolved {
        generation: u64,
        track: Track,
        at: Duration,
        mode: Mode,
        announce: bool,
        playing: bool,
        result: Result<Resolved, ResolveError>,
    },
    Preloaded {
        id: TrackId,
        mode: Mode,
        result: Result<Resolved, ResolveError>,
    },
    DecodeDone {
        generation: u64,
        result: Result<(), String>,
    },
    Reaped {
        producer: Option<PcmIn>,
    },
}

pub(super) struct Active {
    pub(super) generation: u64,
    pub(super) track: Track,
    pub(super) at: Duration,
    pub(super) duration: Option<Duration>,
    pub(super) buffer: Option<Buffer>,
    pub(super) thread: Option<JoinHandle<PcmIn>>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) decode_done: bool,
    pub(super) terminal: bool,
    pub(super) buffering: bool,
}

pub(super) struct Pending {
    pub(super) generation: u64,
    pub(super) track: Track,
    pub(super) at: Duration,
    pub(super) announce: bool,
    pub(super) playing: bool,
    pub(super) epoch: Option<u64>,
    pub(super) prepared: Option<Prepared>,
}
