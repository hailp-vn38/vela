//! Best-effort, bounded execution event delivery.
mod broadcast;
mod emitter;
pub(crate) mod event;
#[cfg(feature = "test-support")]
mod fault;
mod progress;
mod redaction;
mod subscription;
mod types;

pub(crate) use broadcast::ExecutionFeed;
pub(crate) use emitter::Emitter;
#[cfg(feature = "test-support")]
pub use fault::FeedFault;
pub(crate) use progress::ProgressSink;
pub(crate) use redaction::{DeltaFilter, chunks};
pub use subscription::{Subscription, TaskSubscription};
pub(crate) use types::tool_payload;
pub use types::{ExecutionEvent, FeedItem};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
