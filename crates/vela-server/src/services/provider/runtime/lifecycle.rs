use super::{
    ProviderRuntimeManager, ProviderVersion, RuntimeError,
    registry::{DrainScope, IdleDrain},
};
use std::sync::Arc;
use tokio::time::{Instant, timeout_at};

impl ProviderRuntimeManager {
    /// Registry synchronization blocks acquisition before native unload begins.
    /// Timeout stops only this waiter; the owner retains accounting until actual completion.
    pub async fn evict_idle(self: &Arc<Self>) -> Result<usize, RuntimeError> {
        self.drain_idle_until(self.admission_deadline(), DrainScope::Idle, None)
            .await
    }

    pub async fn evict_expired(self: &Arc<Self>) -> Result<usize, RuntimeError> {
        self.drain_idle_until(self.admission_deadline(), DrainScope::Expired, None)
            .await
    }

    async fn drain_idle_until(
        self: &Arc<Self>,
        deadline: Instant,
        scope: DrainScope,
        max_drains: Option<usize>,
    ) -> Result<usize, RuntimeError> {
        self.unload_until(deadline, self.begin_drains(scope, max_drains))
            .await
    }

    /// Clears an unused quarantined resource so its version can be built again. A failure leaves
    /// it quarantined, which the following admission reports.
    pub(super) async fn recover_until(
        self: &Arc<Self>,
        version: &ProviderVersion,
        deadline: Instant,
    ) {
        if let Some(drain) = self.begin_recovery(version) {
            let _ = self.unload_until(deadline, vec![drain]).await;
        }
    }

    async fn unload_until(
        self: &Arc<Self>,
        deadline: Instant,
        drains: Vec<IdleDrain>,
    ) -> Result<usize, RuntimeError> {
        let mut draining = Vec::new();
        for drain in drains {
            let manager = Arc::clone(self);
            let IdleDrain { id, native } = drain;
            let (complete, task) = tokio::sync::oneshot::channel();
            let runtime = tokio::runtime::Handle::current();
            let spawn = std::thread::Builder::new()
                .name("provider-unload".into())
                .spawn(move || {
                    let _context = runtime.enter();
                    let _timer = manager.metrics().timer(super::RuntimePhase::Unload);
                    let acknowledged =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| native.unload()))
                            .unwrap_or(false);
                    manager.finish_drain(id, acknowledged);
                    let _ = complete.send(acknowledged);
                });
            if spawn.is_err() {
                self.finish_drain(id, false);
            }
            draining.push((id, task));
        }
        let mut acknowledged = 0;
        for (id, task) in draining {
            match timeout_at(deadline, task).await {
                Ok(Ok(true)) => acknowledged += 1,
                Ok(_) => return Err(RuntimeError::Quarantined),
                Err(_) => {
                    self.drain_timeout(id);
                    return Err(RuntimeError::Timeout);
                }
            }
        }
        Ok(acknowledged)
    }

    pub(super) async fn evict_pressure_until(
        self: &Arc<Self>,
        deadline: Instant,
    ) -> Result<usize, RuntimeError> {
        self.drain_idle_until(deadline, DrainScope::Idle, Some(1))
            .await
    }

    /// Unloads the longest-idle local runtime to make room for a build that is `shortfall` bytes
    /// short of free RAM. False when idle local runtimes cannot cover the shortfall, the drain
    /// fails, or free RAM does not grow, so a hopeless admission does not unload everything.
    pub(super) async fn evict_for_os_memory(
        self: &Arc<Self>,
        shortfall: u64,
        deadline: Instant,
    ) -> bool {
        if self.idle_local_bytes() < shortfall {
            return false;
        }
        let Some(before) = self.probe_warnings.available(self.probe.as_ref()) else {
            return false;
        };
        match self
            .drain_idle_until(deadline, DrainScope::IdleLocal, Some(1))
            .await
        {
            Ok(0) => return false,
            Ok(_) => self
                .metrics()
                .increment(super::RuntimeCounter::PressureEviction),
            Err(error) => {
                tracing::warn!(?error, shortfall, "eviction for a new runtime failed");
                return false;
            }
        }
        let after = self.probe_warnings.available(self.probe.as_ref());
        tracing::info!(
            before,
            ?after,
            shortfall,
            "evicted idle runtime for a new one"
        );
        after.is_some_and(|after| after > before)
    }

    /// One pressure cycle: while free RAM is below the floor, unload the longest-idle runtime
    /// until RAM recovers, nothing is left to unload, a drain fails, or RAM stops improving.
    /// Returns how many runtimes were unloaded. An unreadable probe does nothing.
    pub async fn relieve_memory_pressure(self: &Arc<Self>) -> usize {
        use super::memory::PRESSURE_FLOOR_BYTES;
        let Some(mut available) = self.probe_warnings.available(self.probe.as_ref()) else {
            return 0;
        };
        if available >= PRESSURE_FLOOR_BYTES {
            return 0;
        }
        let mut drained = 0;
        while available < 2 * PRESSURE_FLOOR_BYTES {
            match self
                .drain_idle_until(self.admission_deadline(), DrainScope::Idle, Some(1))
                .await
            {
                Ok(0) => break,
                Ok(count) => {
                    drained += count;
                    for _ in 0..count {
                        self.metrics()
                            .increment(super::RuntimeCounter::PressureEviction);
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        ?error,
                        available_bytes = available,
                        "memory pressure eviction failed"
                    );
                    break;
                }
            }
            let Some(after) = self.probe_warnings.available(self.probe.as_ref()) else {
                break;
            };
            tracing::info!(
                before = available,
                after,
                "evicted idle runtime under memory pressure"
            );
            if after <= available {
                break;
            }
            available = after;
        }
        drained
    }

    /// All stages use the application's existing deadline. Active leases and unresolved native
    /// builds remain accounted when that deadline expires; there is no replacement or task abort.
    /// Returns `false` early once only quarantined, unreclaimable reservations remain.
    pub async fn shutdown_until(self: &Arc<Self>, deadline: Instant) -> bool {
        self.close();
        loop {
            let _ = self
                .drain_idle_until(deadline, DrainScope::Idle, None)
                .await;
            if self.accounting().reserved_bytes == 0 {
                return true;
            }
            // Quarantined builds keep their reservation forever; waiting cannot return it.
            if Instant::now() >= deadline || self.only_unreclaimable_reserved() {
                return false;
            }
            tokio::time::sleep_until(
                (Instant::now() + std::time::Duration::from_millis(5)).min(deadline),
            )
            .await;
        }
    }
}
