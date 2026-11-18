//! Process-local aggregation for metadata-only LLM token usage.

use crate::{
    database::{Database, DatabaseError, llm_usage as db},
    providers::llm::{TokenUsage, UsageSource},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::Mutex as AsyncMutex, task::JoinHandle};
use tokio_util::sync::CancellationToken;

const FLUSH_INTERVAL: Duration = Duration::from_secs(30);
pub const USAGE_RETENTION_DAYS: i64 = db::RETENTION_DAYS;
const SECONDS_PER_HOUR: i64 = 60 * 60;
const SECONDS_PER_DAY: i64 = 24 * SECONDS_PER_HOUR;

/// The exact outcome of one metered LLM call. Missing upstream usage remains unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsageOutcome {
    Success(Option<TokenUsage>),
    /// The call succeeded through a path that cannot report usage; only the request is counted.
    Unmetered,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageEntry {
    pub provider_key: String,
    pub provider_id: Option<i64>,
    pub model: String,
    pub source: UsageSource,
    pub outcome: UsageOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageFilter {
    /// Inclusive Unix-second lower bound.
    pub since: i64,
    /// Exclusive Unix-second upper bound.
    pub until: i64,
    pub bucket: UsageBucket,
    pub provider_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageBucket {
    Hour,
    Day,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct UsageSeriesPoint {
    pub period_start: i64,
    pub counts: db::UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct UsageModelBreakdown {
    pub model: String,
    pub counts: db::UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct UsageSourceBreakdown {
    pub source: UsageSource,
    pub counts: db::UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct UsageReport {
    pub totals: db::UsageCounts,
    pub series: Vec<UsageSeriesPoint>,
    pub by_model: Vec<UsageModelBreakdown>,
    pub by_source: Vec<UsageSourceBreakdown>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ProviderUsageTotals {
    pub provider_key: String,
    pub provider_id: Option<i64>,
    pub counts: db::UsageCounts,
}

/// Small clock seam keeps UTC bucket boundaries deterministic in tests.
pub(crate) trait UsageClock: fmt::Debug + Send + Sync {
    fn now_seconds(&self) -> i64;
}

#[derive(Debug)]
struct SystemUsageClock;

impl UsageClock for SystemUsageClock {
    fn now_seconds(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BucketKey {
    provider_key: String,
    model: String,
    source: String,
    hour_start: i64,
}

struct Inner {
    database: Database,
    clock: Arc<dyn UsageClock>,
    pending: Mutex<HashMap<BucketKey, db::UsageBucketRow>>,
    flush_lock: AsyncMutex<()>,
}

struct PendingBatch {
    inner: Arc<Inner>,
    rows: Option<Vec<db::UsageBucketRow>>,
}

impl PendingBatch {
    fn take(inner: &Arc<Inner>) -> Self {
        let rows = {
            let mut pending = lock(&inner.pending);
            std::mem::take(&mut *pending).into_values().collect()
        };
        Self {
            inner: Arc::clone(inner),
            rows: Some(rows),
        }
    }

    fn rows(&self) -> &[db::UsageBucketRow] {
        self.rows.as_deref().unwrap_or_default()
    }

    fn commit(&mut self) {
        self.rows = None;
    }
}

impl Drop for PendingBatch {
    fn drop(&mut self) {
        let Some(rows) = self.rows.take() else {
            return;
        };
        let mut pending = lock(&self.inner.pending);
        for row in rows {
            let key = BucketKey {
                provider_key: row.provider_key.clone(),
                model: row.model.clone(),
                source: row.source.clone(),
                hour_start: row.hour_start,
            };
            let restored = pending.entry(key).or_insert_with(|| db::UsageBucketRow {
                counts: db::UsageCounts::default(),
                ..row.clone()
            });
            if restored.provider_id.is_none() {
                restored.provider_id = row.provider_id;
            }
            restored.counts.add_assign(&row.counts);
        }
    }
}

impl fmt::Debug for Inner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LlmUsageLedgerInner")
            .field("pending_buckets", &self.pending_len())
            .finish_non_exhaustive()
    }
}

impl Inner {
    fn pending_len(&self) -> usize {
        lock(&self.pending).len()
    }
}

/// O(1) hot-path recorder; SQL work is limited to periodic or explicit flushes.
#[derive(Clone, Debug)]
pub struct LlmUsageLedger {
    inner: Arc<Inner>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn to_db_count(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl LlmUsageLedger {
    pub fn new(database: Database) -> Self {
        Self::with_clock(database, Arc::new(SystemUsageClock))
    }

    pub(crate) fn with_clock(database: Database, clock: Arc<dyn UsageClock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                clock,
                pending: Mutex::new(HashMap::new()),
                flush_lock: AsyncMutex::new(()),
            }),
        }
    }

    /// Starts the 30-second best-effort flush loop. Shutdown performs its final bounded flush
    /// through `RuntimeLifecycle`, so this worker only stops when the stopping token is cancelled.
    pub fn start_flush_worker(&self, stopping: CancellationToken) -> UsageFlushWorker {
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

    /// Counts one request synchronously, without touching SQLite or awaiting a lock.
    pub fn record(&self, entry: UsageEntry) {
        let now = self.inner.clock.now_seconds().max(0);
        let hour_start = now.div_euclid(SECONDS_PER_HOUR) * SECONDS_PER_HOUR;
        let source = entry.source.as_str().to_owned();
        let key = BucketKey {
            provider_key: entry.provider_key.clone(),
            model: entry.model.clone(),
            source: source.clone(),
            hour_start,
        };
        let mut counts = db::UsageCounts {
            requests: 1,
            ..Default::default()
        };
        match entry.outcome {
            UsageOutcome::Success(Some(usage)) => {
                counts.input_tokens = to_db_count(usage.input_tokens);
                counts.output_tokens = to_db_count(usage.output_tokens);
                counts.cached_input_tokens = usage
                    .cached_input_tokens
                    .map(to_db_count)
                    .unwrap_or_default();
                counts.reasoning_tokens =
                    usage.reasoning_tokens.map(to_db_count).unwrap_or_default();
            }
            UsageOutcome::Success(None) => counts.usage_unknown = 1,
            UsageOutcome::Unmetered => {}
            UsageOutcome::Failed => counts.failed_requests = 1,
        }

        let mut pending = lock(&self.inner.pending);
        let row = pending.entry(key).or_insert_with(|| db::UsageBucketRow {
            provider_key: entry.provider_key,
            provider_id: entry.provider_id,
            model: entry.model,
            source,
            hour_start,
            counts: db::UsageCounts::default(),
        });
        if row.provider_id.is_none() {
            row.provider_id = entry.provider_id;
        }
        row.counts.add_assign(&counts);
    }

    /// Atomically persists pending buckets. A failed transaction restores every counter to RAM.
    pub async fn flush(&self) -> Result<(), DatabaseError> {
        let _flush_guard = self.inner.flush_lock.lock().await;
        let mut batch = PendingBatch::take(&self.inner);
        if batch.rows().is_empty() {
            return Ok(());
        }
        db::upsert_usage_buckets(&self.inner.database, batch.rows()).await?;
        batch.commit();
        Ok(())
    }

    /// Reads flushed rows and overlays the pending in-memory tail.
    pub async fn query(&self, filter: UsageFilter) -> Result<UsageReport, DatabaseError> {
        let _flush_guard = self.inner.flush_lock.lock().await;
        let bucket_width = match filter.bucket {
            UsageBucket::Hour => SECONDS_PER_HOUR,
            UsageBucket::Day => SECONDS_PER_DAY,
        };
        let since_bucket = filter.since.div_euclid(bucket_width) * bucket_width;
        let database_filter = db::UsageDbFilter {
            since: since_bucket,
            until: filter.until,
            provider_key: filter.provider_key.as_deref(),
            daily: filter.bucket == UsageBucket::Day,
        };
        let series = db::usage_series(&self.inner.database, &database_filter).await?;
        let (by_model, by_source) =
            db::usage_breakdown(&self.inner.database, &database_filter).await?;
        let rows: Vec<_> = lock(&self.inner.pending)
            .values()
            .filter(|row| row.hour_start >= since_bucket && row.hour_start < filter.until)
            .filter(|row| {
                filter
                    .provider_key
                    .as_deref()
                    .is_none_or(|provider_key| row.provider_key == provider_key)
            })
            .cloned()
            .collect();

        let mut series = series
            .into_iter()
            .map(|item| (item.period_start, item.counts))
            .collect::<BTreeMap<_, _>>();
        let mut models = by_model
            .into_iter()
            .map(|item| (item.key, item.counts))
            .collect::<BTreeMap<_, _>>();
        let mut sources = by_source
            .into_iter()
            .map(|item| (item.key, item.counts))
            .collect::<BTreeMap<_, _>>();

        for row in rows {
            let period_start = match filter.bucket {
                UsageBucket::Hour => row.hour_start,
                UsageBucket::Day => row.hour_start.div_euclid(SECONDS_PER_DAY) * SECONDS_PER_DAY,
            };
            series
                .entry(period_start)
                .or_default()
                .add_assign(&row.counts);
            models.entry(row.model).or_default().add_assign(&row.counts);
            sources
                .entry(row.source)
                .or_default()
                .add_assign(&row.counts);
        }

        let series = series
            .into_iter()
            .map(|(period_start, counts)| UsageSeriesPoint {
                period_start,
                counts,
            })
            .collect::<Vec<_>>();
        let mut totals = db::UsageCounts::default();
        for item in &series {
            totals.add_assign(&item.counts);
        }
        Ok(UsageReport {
            totals,
            series,
            by_model: models
                .into_iter()
                .map(|(model, counts)| UsageModelBreakdown { model, counts })
                .collect(),
            by_source: sources
                .into_iter()
                .filter_map(|(source, counts)| {
                    UsageSource::parse(&source)
                        .map(|source| UsageSourceBreakdown { source, counts })
                })
                .collect(),
        })
    }

    /// Returns per-provider totals from SQLite plus the in-memory tail for one time range.
    pub async fn totals_by_provider(
        &self,
        since: i64,
        until: i64,
    ) -> Result<Vec<ProviderUsageTotals>, DatabaseError> {
        let _flush_guard = self.inner.flush_lock.lock().await;
        let mut totals = db::usage_totals_by_provider(&self.inner.database, since, until)
            .await?
            .into_iter()
            .map(|row| {
                (
                    row.provider_key.clone(),
                    ProviderUsageTotals {
                        provider_key: row.provider_key,
                        provider_id: row.provider_id,
                        counts: row.counts,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();

        for row in lock(&self.inner.pending)
            .values()
            .filter(|row| row.hour_start >= since && row.hour_start < until)
        {
            let provider =
                totals
                    .entry(row.provider_key.clone())
                    .or_insert_with(|| ProviderUsageTotals {
                        provider_key: row.provider_key.clone(),
                        provider_id: row.provider_id,
                        counts: db::UsageCounts::default(),
                    });
            if provider.provider_id.is_none() {
                provider.provider_id = row.provider_id;
            }
            provider.counts.add_assign(&row.counts);
        }

        Ok(totals.into_values().collect())
    }

    /// Provider keys with recorded calls since an hour cutoff, including the RAM tail.
    pub async fn provider_keys_since(&self, since: i64) -> Result<HashSet<String>, DatabaseError> {
        Ok(self
            .totals_by_provider(since, i64::MAX)
            .await?
            .into_iter()
            .map(|row| row.provider_key)
            .collect())
    }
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
#[path = "tests.rs"]
mod tests;
