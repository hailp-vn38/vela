use std::{
    sync::atomic::Ordering,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::{MusicEvent, PlayFailure, PlaybackClock, innertube::resolve::Resolver};

use super::super::super::PcmIn;
use super::{Active, Controller, Message};

impl<R: Resolver + 'static> Controller<R> {
    pub(super) fn tick(&mut self) {
        self.try_start();
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let written = self.audio.written.load(Ordering::Acquire);
        let consumed = self.audio.consumed.load(Ordering::Acquire);
        let paused = self.audio.paused.load(Ordering::Acquire);
        if !paused {
            let buffering = if written > consumed || active.decode_done {
                false
            } else {
                self.audio.underrun.load(Ordering::Acquire)
            };
            if buffering != active.buffering {
                // Đầu bài/sau seek ring rỗng là bình thường; chỉ ghi khi cạn giữa bài.
                if buffering && consumed > 0 {
                    eprintln!("music: ring PCM cạn, nhạc chờ decoder/mạng");
                }
                active.buffering = buffering;
                let _ = self.events.send(MusicEvent::Buffering {
                    generation: active.generation,
                    on: buffering,
                });
            }
        }
        if active.decode_done && !active.terminal && written <= consumed {
            active.terminal = true;
            let _ = self.events.send(MusicEvent::Ended {
                generation: active.generation,
            });
            self.audio.paused.store(true, Ordering::Release);
        }
        self.publish_clock();
    }

    pub(super) fn publish_clock(&self) {
        let now = Instant::now();
        if let Some(active) = self.active.as_ref() {
            self.clock.send_replace(PlaybackClock {
                generation: active.generation,
                position: self.current_position(active),
                at: now,
                playing: !self.audio.paused.load(Ordering::Acquire) && !active.terminal,
            });
        } else if let Some(pending) = self.pending.as_ref() {
            self.clock.send_replace(PlaybackClock {
                generation: pending.generation,
                position: pending.at,
                at: now,
                playing: pending.playing && !self.audio.paused.load(Ordering::Acquire),
            });
        }
    }

    pub(super) fn current_position(&self, active: &Active) -> Duration {
        let elapsed = Duration::from_secs_f64(
            self.audio.consumed.load(Ordering::Acquire) as f64
                / f64::from(super::super::super::PCM_RATE),
        );
        active.duration.map_or(active.at + elapsed, |duration| {
            (active.at + elapsed).min(duration)
        })
    }

    pub(super) fn fail(&mut self, generation: u64, reason: PlayFailure) {
        if self.latest == Some(generation) {
            self.pending = None;
            let _ = self.events.send(MusicEvent::Failed { generation, reason });
            self.clock.send_replace(PlaybackClock {
                generation,
                position: Duration::ZERO,
                at: Instant::now(),
                playing: false,
            });
        }
    }

    pub(super) fn abort_resolution(&mut self) {
        if let Some(abort) = self.resolving.take() {
            abort.abort();
        }
    }

    pub(super) fn stop_active(&mut self) -> bool {
        let Some(mut active) = self.active.take() else {
            return false;
        };
        active.cancel.store(true, Ordering::Release);
        active.buffer.take();
        if let Some(thread) = active.thread.take() {
            self.reap(thread);
            true
        } else {
            false
        }
    }

    pub(super) fn reap_active_thread(&mut self) {
        if let Some(thread) = self.active.as_mut().and_then(|active| active.thread.take()) {
            self.reap(thread);
        }
    }

    fn reap(&self, thread: JoinHandle<PcmIn>) {
        let tx = self.tx.clone();
        self.rt.spawn_blocking(move || {
            let producer = thread.join().ok();
            let _ = tx.send(Message::Reaped { producer });
        });
    }
}
