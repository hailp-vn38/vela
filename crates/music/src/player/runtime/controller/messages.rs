use std::sync::{Arc, atomic::AtomicBool};

use crate::{
    MusicEvent, PlayFailure,
    innertube::resolve::{Mode, ResolveError, Resolver},
};

use super::super::super::{PcmIn, playback, worker};
use super::{Active, Controller, Message};

impl<R: Resolver + 'static> Controller<R> {
    pub(super) fn message(&mut self, message: Message) {
        match message {
            Message::Resolved {
                generation,
                track,
                at,
                mode,
                announce,
                playing,
                result,
            } => {
                if self.latest != Some(generation) {
                    return;
                }
                self.resolving = None;
                match result {
                    Ok(resolved) => match playback::prepare(
                        &self.rt,
                        &self.http,
                        &self.resolver,
                        &track.id.0,
                        mode,
                        resolved,
                        false,
                    ) {
                        Ok(prepared) => {
                            if let Some(pending) = self.pending.as_mut() {
                                pending.prepared = Some(prepared);
                            }
                        }
                        Err(error) => self.fail(generation, PlayFailure::NotPlayable(error)),
                    },
                    Err(error) => {
                        eprintln!("không lấy được luồng nhạc: {error}");
                        self.fail(generation, play_failure(error));
                    }
                }
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.generation == generation)
                {
                    if let Some(pending) = self.pending.as_mut() {
                        pending.announce = announce;
                        pending.playing = playing;
                        pending.at = at;
                    }
                    self.try_start();
                }
            }
            Message::Preloaded { id, mode, result } => {
                if self.preloading.as_ref() != Some(&id) {
                    return;
                }
                if let Ok(resolved) = result
                    && let Ok(prepared) = playback::prepare(
                        &self.rt,
                        &self.http,
                        &self.resolver,
                        &id.0,
                        mode,
                        resolved,
                        true,
                    )
                {
                    self.preloaded = Some((id, mode, prepared));
                }
            }
            Message::DecodeDone { generation, result } => self.decode_done(generation, result),
            Message::Reaped { producer } => self.reaped(producer),
        }
    }

    fn reaped(&mut self, producer: Option<PcmIn>) {
        if let Some(producer) = producer {
            self.producer = Some(producer);
        }
        if self.producer.is_some() {
            if let Some(pending) = self
                .pending
                .as_mut()
                .filter(|pending| pending.epoch.is_none())
            {
                pending.epoch = Some(self.audio.next_epoch());
                self.stop_epoch_pending = false;
            } else if self.stop_epoch_pending {
                self.audio.next_epoch();
                self.stop_epoch_pending = false;
            }
            self.try_start();
        }
    }

    pub(super) fn try_start(&mut self) {
        if self.producer.is_some()
            && let Some(pending) = self
                .pending
                .as_mut()
                .filter(|pending| pending.epoch.is_none())
        {
            pending.epoch = Some(self.audio.next_epoch());
            self.stop_epoch_pending = false;
        }
        let can_start = self.producer.is_some()
            && self.pending.as_ref().is_some_and(|pending| {
                pending.prepared.is_some()
                    && pending.epoch.is_some_and(|epoch| {
                        self.audio
                            .acked_epoch
                            .load(std::sync::atomic::Ordering::Acquire)
                            == epoch
                    })
            });
        if !can_start {
            return;
        }
        let mut pending = self.pending.take().expect("pending play checked");
        let prepared = pending.prepared.take().expect("prepared play checked");
        let reader = match prepared.buffer.reader() {
            Ok(reader) => reader,
            Err(error) => {
                eprintln!("không đọc được bộ đệm: {error}");
                self.fail(pending.generation, PlayFailure::Network);
                return;
            }
        };
        let duration = prepared.duration.or(pending.track.duration);
        let cancel = Arc::new(AtomicBool::new(false));
        let tx = self.tx.clone();
        let generation = pending.generation;
        let input = self.producer.take().expect("producer checked");
        let thread = worker::start(
            reader,
            prepared.codec,
            prepared.segments,
            pending.at,
            duration,
            prepared.loudness_db,
            input,
            Arc::clone(&cancel),
            move |result| {
                let _ = tx.send(Message::DecodeDone { generation, result });
            },
        );
        if pending.announce {
            let _ = self.events.send(MusicEvent::Started {
                generation,
                duration: duration.unwrap_or_default(),
            });
        }
        self.active = Some(Active {
            generation,
            track: pending.track,
            at: pending.at,
            duration,
            buffer: Some(prepared.buffer),
            thread: Some(thread),
            cancel,
            decode_done: false,
            terminal: false,
            buffering: false,
        });
    }

    fn decode_done(&mut self, generation: u64, result: Result<(), String>) {
        let Some(active) = self.active.as_ref() else {
            return;
        };
        if active.generation != generation {
            return;
        }
        let refused = active
            .buffer
            .as_ref()
            .is_some_and(|buffer| buffer.is_refused());
        if result.is_err() && refused && !self.force_hls {
            let track = active.track.clone();
            let at = self.current_position(active);
            let playing = !self.audio.paused.load(std::sync::atomic::Ordering::Acquire);
            self.force_hls = true;
            self.switch(generation, track, at, false, playing, Mode::Hls, None);
            return;
        }
        if let Some(active) = self.active.as_mut() {
            active.decode_done = true;
            if let Err(error) = &result {
                eprintln!("giải mã dừng giữa bài: {error}");
                active.terminal = true;
                let _ = self.events.send(MusicEvent::Failed {
                    generation,
                    reason: PlayFailure::Network,
                });
            }
            active.buffer.take();
            self.reap_active_thread();
        }
    }
}

fn play_failure(error: ResolveError) -> PlayFailure {
    match error {
        ResolveError::NeedsAccount => PlayFailure::NeedsAccount,
        ResolveError::NotPlayable | ResolveError::Refused { .. } => {
            PlayFailure::NotPlayable(error.to_string())
        }
        ResolveError::Http(reqwest::StatusCode::FORBIDDEN) => PlayFailure::Forbidden,
        ResolveError::Api(_) | ResolveError::Http(_) | ResolveError::InvalidResponse(_) => {
            PlayFailure::Network
        }
    }
}
