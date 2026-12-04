//! SQLite ownership for learned provider runtime memory estimates.

use super::{Database, DatabaseError, map_sqlx_error};
use crate::services::provider::runtime::{EstimateStore, StoreError};

/// Every stored `(fingerprint, peak_bytes)`.
pub async fn load_all(database: &Database) -> Result<Vec<(String, u64)>, DatabaseError> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT fingerprint, peak_bytes FROM provider_runtime_memory_estimates")
            .fetch_all(&database.pool)
            .await
            .map_err(map_sqlx_error)?;
    Ok(valid_estimates(rows))
}

/// Drops rows whose stored size is negative: a corrupt value must not become a zero estimate.
fn valid_estimates(rows: Vec<(String, i64)>) -> Vec<(String, u64)> {
    rows.into_iter()
        .filter_map(|(fingerprint, bytes)| match u64::try_from(bytes) {
            Ok(bytes) => Some((fingerprint, bytes)),
            Err(_) => {
                tracing::warn!(%fingerprint, bytes, "ignoring corrupt provider runtime estimate");
                None
            }
        })
        .collect()
}

/// Stores `max(stored, peak_bytes)` and counts the sample.
pub async fn record(
    database: &Database,
    fingerprint: &str,
    adapter: &str,
    peak_bytes: u64,
) -> Result<(), DatabaseError> {
    sqlx::query(
        "INSERT INTO provider_runtime_memory_estimates \
         (fingerprint, adapter, peak_bytes, samples, updated_at) \
         VALUES (?, ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) \
         ON CONFLICT(fingerprint) DO UPDATE SET \
            peak_bytes = max(peak_bytes, excluded.peak_bytes), \
            samples = samples + 1, \
            updated_at = excluded.updated_at",
    )
    .bind(fingerprint)
    .bind(adapter)
    .bind(i64::try_from(peak_bytes).unwrap_or(i64::MAX))
    .execute(&database.pool)
    .await
    .map(|_| ())
    .map_err(map_sqlx_error)
}

/// Estimate store backed by the application database.
///
/// The stored values are read once in [`DatabaseEstimateStore::load`] and `load_all` returns that
/// snapshot, so the manager can be created from async code. `record` blocks on the runtime the
/// store was loaded in and must be called from a thread that is not a runtime worker, as the
/// provider-load thread is.
pub struct DatabaseEstimateStore {
    database: Database,
    runtime: tokio::runtime::Handle,
    loaded: Vec<(String, u64)>,
}

impl DatabaseEstimateStore {
    /// An unreadable table is logged and treated as empty: estimates are an optimisation.
    pub async fn load(database: Database) -> Self {
        let loaded = load_all(&database).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "provider runtime estimates unreadable; starting empty");
            Vec::new()
        });
        Self {
            database,
            runtime: tokio::runtime::Handle::current(),
            loaded,
        }
    }
}

impl EstimateStore for DatabaseEstimateStore {
    fn load_all(&self) -> Vec<(String, u64)> {
        self.loaded.clone()
    }

    fn record(&self, fingerprint: &str, adapter: &str, peak_bytes: u64) -> Result<(), StoreError> {
        debug_assert!(
            tokio::runtime::Handle::try_current().is_err(),
            "DatabaseEstimateStore::record blocks and must not run on a runtime worker"
        );
        self.runtime
            .block_on(record(&self.database, fingerprint, adapter, peak_bytes))
            .map_err(|error| {
                tracing::warn!(%error, "provider runtime estimate not stored");
                StoreError
            })
    }
}

#[cfg(test)]
mod tests {
    use super::valid_estimates;

    #[test]
    fn negative_rows_are_skipped_not_zeroed() {
        let rows = vec![("bad".to_string(), -5), ("good".to_string(), 7)];
        assert_eq!(valid_estimates(rows), vec![("good".to_string(), 7)]);
    }
}
