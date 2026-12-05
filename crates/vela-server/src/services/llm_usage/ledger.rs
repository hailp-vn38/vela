//! Generic RAM-side usage ledger: merges counters per bucket key and flushes them in batches.

use crate::database::{DatabaseError, llm_usage::UsageCounts};
use std::{
    collections::HashMap,
    fmt,
    future::Future,
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{sync::Mutex as AsyncMutex, task::JoinHandle};
use tokio_util::sync::CancellationToken;

const FLUSH_INTERVAL: Duration = Duration::from_secs(30);

/// Identity of one aggregate bucket. `absorb` lets a later entry fill metadata that the first
/// entry of the bucket did not carry, without splitting the bucket.
pub(crate) trait BucketKey: Clone + Eq + Hash + fmt::Debug + Send + Sync + 'static {
    fn absorb(&mut self, _later: &Self) {}
}

/// Persists a batch of buckets. Each row is accumulated into storage, never replaced.
pub(crate) trait UsageSink<K>: Send + Sync + 'static {
    fn flush(
        &self,
        buckets: &[(K, UsageCounts)],
    ) -> impl Future<Output = Result<(), DatabaseError>> + Send;
}

struct Inner<K: BucketKey, S> {
    sink: S,
    pending: Mutex<HashMap<K, UsageCounts>>,
    flush_lock: AsyncMutex<()>,
}

/// O(1) hot-path recorder; sink work is limited to periodic or explicit flushes.
pub(crate) struct UsageLedger<K: BucketKey, S> {
    inner: Arc<Inner<K, S>>,
}

impl<K: BucketKey, S> Clone for UsageLedger<K, S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<K: BucketKey, S> fmt::Debug for UsageLedger<K, S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UsageLedger")
            .field("pending_buckets", &lock(&self.inner.pending).len())
            .finish_non_exhaustive()
    }
}

/// Owns the pending counters taken for one flush. Dropping it without `commit` restores them.
struct PendingBatch<K: BucketKey, S> {
    inner: Arc<Inner<K, S>>,
    rows: Option<Vec<(K, UsageCounts)>>,
}

impl<K: BucketKey, S> PendingBatch<K, S> {
    fn take(inner: &Arc<Inner<K, S>>) -> Self {
        let rows = {
            let mut pending = lock(&inner.pending);
            std::mem::take(&mut *pending).into_iter().collect()
        };
        Self {
            inner: Arc::clone(inner),
            rows: Some(rows),
        }
    }

    fn rows(&self) -> &[(K, UsageCounts)] {
        self.rows.as_deref().unwrap_or_default()
    }

    fn commit(&mut self) {
        self.rows = None;
    }
}

impl<K: BucketKey, S> Drop for PendingBatch<K, S> {
    fn drop(&mut self) {
        let Some(rows) = self.rows.take() else {
            return;
        };
        let mut pending = lock(&self.inner.pending);
        for (key, counts) in rows {
            merge_into(&mut pending, key, counts);
        }
    }
}

impl<K: BucketKey, S: UsageSink<K>> UsageLedger<K, S> {
    pub(crate) fn new(sink: S) -> Self {
        Self {
            inner: Arc::new(Inner {
                sink,
                pending: Mutex::new(HashMap::new()),
                flush_lock: AsyncMutex::new(()),
            }),
        }
    }

    /// Starts the periodic flush loop. The loop only stops when the stopping token is cancelled;
    /// the owner performs its final bounded flush on shutdown.
    pub(crate) fn start_flush_worker(&self, stopping: CancellationToken) -> UsageFlushWorker {
        let ledger = self.clone();
        let task = tokio::spawn(async move {
            let mut interval = tokio::time::interval(FLUSH_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = stopping.cancelled() => break,
                    _ = interval.tick() => {
                        if let Err(error) = ledger.flush().await {
                            tracing::warn!(event = "llm_usage_flush_failed", reason = %error,
                                "An LLM usage flush failed; pending counters remain available for the next run");
                        }
                    }
                }
            }
        });
        UsageFlushWorker { task }
    }

    /// Adds counters to a bucket synchronously, without touching the sink or awaiting a lock.
    pub(crate) fn record(&self, key: K, counts: UsageCounts) {
        merge_into(&mut lock(&self.inner.pending), key, counts);
    }

    /// Persists pending buckets. A failed flush restores every counter to RAM.
    pub(crate) async fn flush(&self) -> Result<(), DatabaseError> {
        let _flush_guard = self.inner.flush_lock.lock().await;
        let mut batch = PendingBatch::take(&self.inner);
        if batch.rows().is_empty() {
            return Ok(());
        }
        self.inner.sink.flush(batch.rows()).await?;
        batch.commit();
        Ok(())
    }

    /// Serialises readers against flushes so a query never sees a row both flushed and pending.
    pub(crate) async fn lock_flush(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.inner.flush_lock.lock().await
    }

    pub(crate) fn sink(&self) -> &S {
        &self.inner.sink
    }

    pub(crate) fn pending_snapshot(&self) -> Vec<(K, UsageCounts)> {
        lock(&self.inner.pending)
            .iter()
            .map(|(key, counts)| (key.clone(), counts.clone()))
            .collect()
    }
}

fn merge_into<K: BucketKey>(pending: &mut HashMap<K, UsageCounts>, key: K, counts: UsageCounts) {
    match pending.remove_entry(&key) {
        Some((mut existing, mut total)) => {
            existing.absorb(&key);
            total.add_assign(&counts);
            pending.insert(existing, total);
        }
        None => {
            pending.insert(key, counts);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Owns and cancels the periodic worker with the process state that started it.
pub struct UsageFlushWorker {
    task: JoinHandle<()>,
}

impl Drop for UsageFlushWorker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct TestKey {
        bucket: &'static str,
        hour_start: i64,
    }

    impl BucketKey for TestKey {}

    #[derive(Default)]
    struct MemorySink {
        flushed: Mutex<Vec<(TestKey, UsageCounts)>>,
        flush_calls: AtomicUsize,
    }

    impl UsageSink<TestKey> for MemorySink {
        async fn flush(&self, buckets: &[(TestKey, UsageCounts)]) -> Result<(), DatabaseError> {
            self.flush_calls.fetch_add(1, Ordering::SeqCst);
            lock(&self.flushed).extend(buckets.iter().cloned());
            Ok(())
        }
    }

    fn counts(requests: i64) -> UsageCounts {
        UsageCounts {
            requests,
            ..Default::default()
        }
    }

    fn key(bucket: &'static str, hour_start: i64) -> TestKey {
        TestKey { bucket, hour_start }
    }

    #[tokio::test]
    async fn llm_usage_generic_ledger_merges_same_bucket_and_splits_other_hours() {
        let ledger = UsageLedger::new(MemorySink::default());
        ledger.record(key("a", 3600), counts(1));
        ledger.record(key("a", 3600), counts(2));
        ledger.record(key("a", 7200), counts(4));

        let mut pending = ledger.pending_snapshot();
        pending.sort_by_key(|(key, _)| key.hour_start);
        assert_eq!(
            pending,
            vec![(key("a", 3600), counts(3)), (key("a", 7200), counts(4))]
        );
    }

    #[tokio::test]
    async fn llm_usage_generic_ledger_flush_persists_every_pending_bucket() {
        let ledger = UsageLedger::new(MemorySink::default());
        ledger.record(key("a", 3600), counts(1));
        ledger.record(key("b", 3600), counts(2));
        ledger.flush().await.expect("flush pending buckets");

        assert!(ledger.pending_snapshot().is_empty());
        let flushed = lock(&ledger.inner.sink.flushed).clone();
        assert_eq!(flushed.len(), 2);
        let total: i64 = flushed.iter().map(|(_, counts)| counts.requests).sum();
        assert_eq!(total, 3);

        ledger.flush().await.expect("empty flush is a no-op");
        assert_eq!(ledger.inner.sink.flush_calls.load(Ordering::SeqCst), 1);
    }
}
