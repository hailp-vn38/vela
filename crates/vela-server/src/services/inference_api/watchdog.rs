//! The Request Limits of one Inference API call (ADR 0132): `first_byte` bounds the wait for the
//! first event, `idle` the quiet time after each event, and `max_total` the whole call, opening
//! included. Every event counts as activity here, as it does on the agent route.

use orchestrator::RequestLimits;
use tokio::time::Instant;

/// The deadline of one call. It moves forward with each event the call receives.
pub(super) struct Watchdog {
    limits: RequestLimits,
    started_at: Instant,
    last_event_at: Option<Instant>,
}

impl Watchdog {
    /// Starts the clock now, before the upstream stream opens.
    pub(super) fn start(limits: RequestLimits) -> Self {
        Self {
            limits,
            started_at: Instant::now(),
            last_event_at: None,
        }
    }

    /// The instant the call is cut if no event arrives before it.
    pub(super) fn deadline(&self) -> Instant {
        let quiet_until = match self.last_event_at {
            Some(at) => at + self.limits.idle,
            None => self.started_at + self.limits.first_byte,
        };
        quiet_until.min(self.started_at + self.limits.max_total)
    }

    pub(super) fn record_event(&mut self) {
        self.last_event_at = Some(Instant::now());
    }
}
