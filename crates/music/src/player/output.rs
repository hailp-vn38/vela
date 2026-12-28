use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use rtrb::{Consumer, Producer, RingBuffer};

pub(crate) const PCM_RATE: u32 = 48_000;

pub(crate) struct AudioState {
    pub(super) paused: AtomicBool,
    pub(super) epoch: AtomicU64,
    pub(super) acked_epoch: AtomicU64,
    pub(super) written: AtomicU64,
    pub(super) consumed: AtomicU64,
    pub(super) underrun: AtomicBool,
}

impl AudioState {
    pub(crate) fn new() -> Self {
        Self {
            paused: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
            acked_epoch: AtomicU64::new(0),
            written: AtomicU64::new(0),
            consumed: AtomicU64::new(0),
            underrun: AtomicBool::new(false),
        }
    }

    /// Starts a new stream. The producer is parked, so `written` resets here;
    /// `consumed` and `underrun` reset in `PcmOut::pull` when it acks the epoch,
    /// so a pull already running on the old stream cannot leak into the new one.
    pub(super) fn next_epoch(&self) -> u64 {
        self.written.store(0, Ordering::Relaxed);
        self.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }
}

pub struct PcmIn {
    producer: Producer<f32>,
    state: Arc<AudioState>,
}

impl PcmIn {
    pub fn push(&mut self, sample: f32) -> Result<(), f32> {
        self.producer.push(sample).map_err(|error| match error {
            rtrb::PushError::Full(sample) => sample,
        })?;
        self.state.written.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn push_slice(&mut self, samples: &[f32]) -> usize {
        let mut pushed = 0;
        for sample in samples {
            if self.push(*sample).is_err() {
                break;
            }
            pushed += 1;
        }
        pushed
    }
}

pub struct PcmOut {
    consumer: Consumer<f32>,
    state: Arc<AudioState>,
    observed_epoch: u64,
}

impl PcmOut {
    /// Luồng mà `pull` gần nhất đã đọc; đổi khi play/seek bắt đầu luồng mới.
    pub fn stream(&self) -> u64 {
        self.observed_epoch
    }

    pub fn pull(&mut self, output: &mut [f32]) -> usize {
        output.fill(0.0);
        let epoch = self.state.epoch.load(Ordering::Acquire);
        if epoch != self.observed_epoch {
            while self.consumer.pop().is_ok() {}
            self.state.consumed.store(0, Ordering::Relaxed);
            self.state.underrun.store(false, Ordering::Relaxed);
            self.observed_epoch = epoch;
            self.state.acked_epoch.store(epoch, Ordering::Release);
        }
        if self.state.paused.load(Ordering::Acquire) {
            return 0;
        }

        let mut count = 0;
        for sample in output.iter_mut() {
            match self.consumer.pop() {
                Ok(value) => {
                    *sample = value;
                    count += 1;
                }
                Err(_) => break,
            }
        }
        self.state
            .consumed
            .fetch_add(count as u64, Ordering::AcqRel);
        self.state.underrun.store(
            count < output.len() && !output.is_empty(),
            Ordering::Release,
        );
        count
    }
}

pub(super) fn ring_with_state(capacity: usize, state: Arc<AudioState>) -> (PcmIn, PcmOut) {
    let (producer, consumer) = RingBuffer::new(capacity);
    (
        PcmIn {
            producer,
            state: Arc::clone(&state),
        },
        PcmOut {
            consumer,
            state,
            observed_epoch: 0,
        },
    )
}
