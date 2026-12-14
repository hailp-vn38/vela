//! When to sync: once writes settle, and on a fixed interval.

use super::WikiSync;
use crate::vault::VaultEvent;
use std::time::Duration;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::Instant;

/// Decides when the host should call `run`. It hears every vault write,
/// whatever its origin; sync's own merges and generated files do not count.
pub struct SyncScheduler {
    events: broadcast::Receiver<VaultEvent>,
    debounce: Duration,
    interval: Duration,
    last_write: Option<Instant>,
    next_periodic: Instant,
}

impl WikiSync<'_> {
    /// A scheduler that hears writes from now on; the first periodic sync is
    /// due `interval` from now.
    pub fn scheduler(&self, debounce: Duration, interval: Duration) -> SyncScheduler {
        SyncScheduler {
            events: self.vault.subscribe(),
            debounce,
            interval,
            last_write: None,
            next_periodic: Instant::now() + interval,
        }
    }
}

impl SyncScheduler {
    /// Resolves when a sync is due: `debounce` after a write with no later
    /// write, or `interval` after the last sync.
    pub async fn due(&mut self) {
        loop {
            let deadline = match self.last_write {
                Some(written) => (written + self.debounce).min(self.next_periodic),
                None => self.next_periodic,
            };
            match tokio::time::timeout_at(deadline, self.events.recv()).await {
                Err(_) => return,
                // A lagged receiver has missed writes; treat that as one.
                Ok(Ok(VaultEvent::Changed { .. }) | Err(RecvError::Lagged(_))) => {
                    self.last_write = Some(Instant::now());
                }
                Ok(Ok(_)) => {}
                Ok(Err(RecvError::Closed)) => {
                    tokio::time::sleep_until(deadline).await;
                    return;
                }
            }
        }
    }

    /// Call after each sync attempt. Writes that arrive during the sync are
    /// still queued and make the next one due.
    pub fn synced(&mut self) {
        self.last_write = None;
        self.next_periodic = Instant::now() + self.interval;
    }
}
