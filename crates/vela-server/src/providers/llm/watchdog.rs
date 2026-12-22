//! The Request Limits of one LLM call (ADR 0132): `first_byte` bounds the wait for the first event
//! that counts, `idle` the quiet time after each one, and `max_total` the whole call, opening
//! included. The caller decides which events count: the Inference API counts every event, the
//! Voice Session only text and tool calls.

use orchestrator::RequestLimits;
use tokio::time::Instant;

/// The deadline of one call. It moves forward with each event the caller records.
pub(crate) struct Watchdog {
    limits: RequestLimits,
    started_at: Instant,
    last_event_at: Option<Instant>,
}

impl Watchdog {
    /// Starts the clock now, before the upstream stream opens.
    pub(crate) fn start(limits: RequestLimits) -> Self {
        Self {
            limits,
            started_at: Instant::now(),
            last_event_at: None,
        }
    }

    pub(crate) fn started_at(&self) -> Instant {
        self.started_at
    }

    /// The instant the call is cut if no counted event arrives before it.
    pub(crate) fn deadline(&self) -> Instant {
        let quiet_until = match self.last_event_at {
            Some(at) => at + self.limits.idle,
            None => self.started_at + self.limits.first_byte,
        };
        quiet_until.min(self.max_total_at())
    }

    /// The instant the whole call is cut, whatever arrives.
    pub(crate) fn max_total_at(&self) -> Instant {
        self.started_at + self.limits.max_total
    }

    pub(crate) fn record_event(&mut self) {
        self.last_event_at = Some(Instant::now());
    }
}
