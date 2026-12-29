//! Wall-clock port. Timeouts and intervals keep using `tokio::time`; only calendar times
//! (task timestamps, due times) go through a [`Clock`].
use jiff::Timestamp;

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// The system clock; the default of `OrchestratorBuilder`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}
