use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use crate::{
    MusicCommand, PlaybackClock, Track, TrackId,
    innertube::resolve::{Mode, Resolver},
};

use super::super::super::playback;
use super::{Controller, Message, Pending};

impl<R: Resolver + 'static> Controller<R> {
    pub(super) fn command(&mut self, command: MusicCommand) {
        match command {
            MusicCommand::Play {
                generation,
                track,
                at,
            } => {
                self.audio.paused.store(false, Ordering::Release);
                let mode = if self.force_hls {
                    Mode::Hls
                } else {
                    Mode::File
                };
                self.preloading = None;
                let prepared = self
                    .preloaded
                    .take()
                    .filter(|(id, cached_mode, _)| *id == track && *cached_mode == mode)
                    .map(|(_, _, prepared)| prepared);
                self.switch(
                    generation,
                    Track {
                        id: track,
                        title: String::new(),
                        artists: Vec::new(),
                        album: None,
                        duration: None,
                        cover_url: None,
                    },
                    at,
                    true,
                    true,
                    mode,
                    prepared,
                );
            }
            MusicCommand::Preload { track } => self.preload(track),
            MusicCommand::Pause => {
                self.audio.paused.store(true, Ordering::Release);
                self.publish_clock();
            }
            MusicCommand::Resume => {
                self.audio.paused.store(false, Ordering::Release);
                self.publish_clock();
            }
            MusicCommand::Seek(at) => {
                let Some(active) = self.active.as_ref() else {
                    return;
                };
                if active.terminal {
                    return;
                }
                let generation = active.generation;
                let track = active.track.clone();
                let playing = !self.audio.paused.load(Ordering::Acquire);
                let mode = if self.force_hls {
                    Mode::Hls
                } else {
                    Mode::File
                };
                self.switch(generation, track, at, false, playing, mode, None);
            }
            MusicCommand::Stop => {
                let last_clock = self.clock.borrow().clone();
                self.pending = None;
                self.latest = None;
                self.audio.paused.store(true, Ordering::Release);
                self.abort_resolution();
                self.stop_epoch_pending = self.stop_active() || self.producer.is_none();
                if !self.stop_epoch_pending {
                    self.audio.next_epoch();
                }
                self.clock.send_replace(PlaybackClock {
                    generation: last_clock.generation,
                    position: last_clock.position,
                    at: Instant::now(),
                    playing: false,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn switch(
        &mut self,
        generation: u64,
        track: Track,
        at: Duration,
        announce: bool,
        playing: bool,
        mode: Mode,
        prepared: Option<playback::Prepared>,
    ) {
        self.abort_resolution();
        let stopping_thread = self.stop_active() || self.producer.is_none();
        self.stop_epoch_pending = false;
        self.latest = Some(generation);
        let epoch = (!stopping_thread).then(|| self.audio.next_epoch());
        self.audio.paused.store(!playing, Ordering::Release);
        self.pending = Some(Pending {
            generation,
            track: track.clone(),
            at,
            announce,
            playing,
            epoch,
            prepared,
        });
        self.clock.send_replace(PlaybackClock {
            generation,
            position: at,
            at: Instant::now(),
            playing,
        });
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.prepared.is_some())
        {
            self.try_start();
        } else {
            let resolver = Arc::clone(&self.resolver);
            let tx = self.tx.clone();
            let track_for_result = track.clone();
            let task = self.rt.spawn(async move {
                let result = resolver.resolve(&track_for_result.id.0, mode).await;
                let _ = tx.send(Message::Resolved {
                    generation,
                    track: track_for_result,
                    at,
                    mode,
                    announce,
                    playing,
                    result,
                });
            });
            self.resolving = Some(task.abort_handle());
        }
    }

    /// Preloads the next track. Only one is kept: a newer request drops the
    /// older prepared buffer and its download.
    fn preload(&mut self, id: TrackId) {
        if self.preloading.as_ref() == Some(&id) {
            return;
        }
        self.preloaded = None;
        self.preloading = Some(id.clone());
        let mode = if self.force_hls {
            Mode::Hls
        } else {
            Mode::File
        };
        let resolver = Arc::clone(&self.resolver);
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let result = resolver.resolve(&id.0, mode).await;
            let _ = tx.send(Message::Preloaded { id, mode, result });
        });
    }
}
