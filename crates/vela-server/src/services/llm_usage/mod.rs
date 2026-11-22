//! Process-local aggregation for metadata-only LLM token usage.

pub(crate) mod ledger;

use crate::{
    database::{Database, DatabaseError, llm_usage as db},
    providers::llm::{TokenUsage, UsageSource},
};
use ledger::{BucketKey, UsageLedger, UsageSink};
pub use ledger::UsageFlushWorker;
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio_util::sync::CancellationToken;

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

/// Provider bucket identity. `provider_id` is metadata: it does not split a bucket.
#[derive(Clone, Debug)]
struct ProviderBucketKey {
    provider_key: String,
    provider_id: Option<i64>,
    model: String,
    source: String,
    hour_start: i64,
}

impl PartialEq for ProviderBucketKey {
    fn eq(&self, other: &Self) -> bool {
        self.provider_key == other.provider_key
            && self.model == other.model
            && self.source == other.source
            && self.hour_start == other.hour_start
    }
}

impl Eq for ProviderBucketKey {}

impl Hash for ProviderBucketKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.provider_key.hash(state);
        self.model.hash(state);
        self.source.hash(state);
        self.hour_start.hash(state);
    }
}

impl BucketKey for ProviderBucketKey {
    fn absorb(&mut self, later: &Self) {
        if self.provider_id.is_none() {
            self.provider_id = later.provider_id;
        }
    }
}

struct ProviderUsageSink {
    database: Database,
}

impl UsageSink<ProviderBucketKey> for ProviderUsageSink {
    async fn flush(
        &self,
        buckets: &[(ProviderBucketKey, db::UsageCounts)],
    ) -> Result<(), DatabaseError> {
        let rows: Vec<_> = buckets
            .iter()
            .map(|(key, counts)| db::UsageBucketRow {
                provider_key: key.provider_key.clone(),
                provider_id: key.provider_id,
                model: key.model.clone(),
                source: key.source.clone(),
                hour_start: key.hour_start,
                counts: counts.clone(),
            })
            .collect();
        db::upsert_usage_buckets(&self.database, &rows).await
    }
}

fn to_db_count(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// The counters one call adds to its bucket. Shared by the provider ledger and the key ledger.
pub(crate) fn outcome_counts(outcome: UsageOutcome) -> db::UsageCounts {
    let mut counts = db::UsageCounts {
        requests: 1,
        ..Default::default()
    };
    match outcome {
        UsageOutcome::Success(Some(usage)) => {
            counts.input_tokens = to_db_count(usage.input_tokens);
            counts.output_tokens = to_db_count(usage.output_tokens);
            counts.cached_input_tokens = usage
                .cached_input_tokens
                .map(to_db_count)
                .unwrap_or_default();
            counts.reasoning_tokens = usage.reasoning_tokens.map(to_db_count).unwrap_or_default();
        }
        UsageOutcome::Success(None) => counts.usage_unknown = 1,
        UsageOutcome::Unmetered => {}
        UsageOutcome::Failed => counts.failed_requests = 1,
    }
    counts
}

/// O(1) hot-path recorder for provider usage; SQL work is limited to periodic or explicit flushes.
#[derive(Clone, Debug)]
pub struct LlmUsageLedger {
    clock: Arc<dyn UsageClock>,
    ledger: UsageLedger<ProviderBucketKey, ProviderUsageSink>,
}

impl LlmUsageLedger {
    pub fn new(database: Database) -> Self {
        Self::with_clock(database, Arc::new(SystemUsageClock))
    }

    pub(crate) fn with_clock(database: Database, clock: Arc<dyn UsageClock>) -> Self {
        Self {
            clock,
            ledger: UsageLedger::new(ProviderUsageSink { database }),
        }
    }

    /// Starts the 30-second best-effort flush loop. Shutdown performs its final bounded flush
    /// through `RuntimeLifecycle`, so this worker only stops when the stopping token is cancelled.
    pub fn start_flush_worker(&self, stopping: CancellationToken) -> UsageFlushWorker {
        self.ledger.start_flush_worker(stopping)
    }

    /// Counts one request synchronously, without touching SQLite or awaiting a lock.
    pub fn record(&self, entry: UsageEntry) {
        let now = self.clock.now_seconds().max(0);
        let hour_start = now.div_euclid(SECONDS_PER_HOUR) * SECONDS_PER_HOUR;
        let key = ProviderBucketKey {
            provider_key: entry.provider_key,
            provider_id: entry.provider_id,
            model: entry.model,
            source: entry.source.as_str().to_owned(),
            hour_start,
        };
        self.ledger.record(key, outcome_counts(entry.outcome));
    }

    /// Atomically persists pending buckets. A failed transaction restores every counter to RAM.
    pub async fn flush(&self) -> Result<(), DatabaseError> {
        self.ledger.flush().await
    }

    /// Reads flushed rows and overlays the pending in-memory tail.
    pub async fn query(&self, filter: UsageFilter) -> Result<UsageReport, DatabaseError> {
        let _flush_guard = self.ledger.lock_flush().await;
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
        let series = db::usage_series(self.database(), &database_filter).await?;
        let (by_model, by_source) =
            db::usage_breakdown(self.database(), &database_filter).await?;
        let rows: Vec<_> = self
            .ledger
            .pending_snapshot()
            .into_iter()
            .filter(|(key, _)| key.hour_start >= since_bucket && key.hour_start < filter.until)
            .filter(|(key, _)| {
                filter
                    .provider_key
                    .as_deref()
                    .is_none_or(|provider_key| key.provider_key == provider_key)
            })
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

        for (key, counts) in rows {
            let period_start = match filter.bucket {
                UsageBucket::Hour => key.hour_start,
                UsageBucket::Day => key.hour_start.div_euclid(SECONDS_PER_DAY) * SECONDS_PER_DAY,
            };
            series.entry(period_start).or_default().add_assign(&counts);
            models.entry(key.model).or_default().add_assign(&counts);
            sources.entry(key.source).or_default().add_assign(&counts);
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
        let _flush_guard = self.ledger.lock_flush().await;
        let mut totals = db::usage_totals_by_provider(self.database(), since, until)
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

        for (key, counts) in self.ledger.pending_snapshot() {
            if key.hour_start < since || key.hour_start >= until {
                continue;
            }
            let provider =
                totals
                    .entry(key.provider_key.clone())
                    .or_insert_with(|| ProviderUsageTotals {
                        provider_key: key.provider_key.clone(),
                        provider_id: key.provider_id,
                        counts: db::UsageCounts::default(),
                    });
            if provider.provider_id.is_none() {
                provider.provider_id = key.provider_id;
            }
            provider.counts.add_assign(&counts);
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

    fn database(&self) -> &Database {
        &self.ledger.sink().database
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
