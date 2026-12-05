//! Usage per Inference API Key, hourly: the generic usage ledger keyed by key and API Model Id.

use crate::{
    database::{
        Database, DatabaseError, inference_api::usage::KeyUsageRow, llm_usage::UsageCounts,
    },
    services::llm_usage::{
        UsageFlushWorker, UsageOutcome,
        ledger::{BucketKey, UsageLedger, UsageSink},
        outcome_counts,
    },
};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

const SECONDS_PER_HOUR: i64 = 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct KeyBucket {
    api_key_id: i64,
    model_id: String,
    hour_start: i64,
}

impl BucketKey for KeyBucket {}

struct KeyUsageSink {
    database: Database,
}

impl UsageSink<KeyBucket> for KeyUsageSink {
    async fn flush(&self, buckets: &[(KeyBucket, UsageCounts)]) -> Result<(), DatabaseError> {
        let rows: Vec<KeyUsageRow> = buckets
            .iter()
            .map(|(key, counts)| KeyUsageRow {
                api_key_id: key.api_key_id,
                model_id: key.model_id.clone(),
                hour_start: key.hour_start,
                counts: counts.clone(),
            })
            .collect();
        self.database.upsert_inference_api_usage(&rows).await
    }
}

/// Counts Inference API calls per key. SQL work happens only on the periodic or explicit flush.
pub(crate) struct InferenceUsageLedger {
    ledger: UsageLedger<KeyBucket, KeyUsageSink>,
}

impl InferenceUsageLedger {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            ledger: UsageLedger::new(KeyUsageSink { database }),
        }
    }

    pub(crate) fn start_flush_worker(&self, stopping: CancellationToken) -> UsageFlushWorker {
        self.ledger.start_flush_worker(stopping)
    }

    /// Counts one call synchronously in the hour of now.
    pub(crate) fn record(&self, api_key_id: i64, model_id: &str, outcome: UsageOutcome) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs().min(i64::MAX as u64) as i64)
            .unwrap_or_default();
        let hour_start = now.div_euclid(SECONDS_PER_HOUR) * SECONDS_PER_HOUR;
        self.ledger.record(
            KeyBucket {
                api_key_id,
                model_id: model_id.to_owned(),
                hour_start,
            },
            outcome_counts(outcome),
        );
    }

    pub(crate) async fn flush(&self) -> Result<(), DatabaseError> {
        self.ledger.flush().await
    }
}
