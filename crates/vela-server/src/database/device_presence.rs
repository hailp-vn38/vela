//! The presence columns of `devices`.
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};
use std::collections::HashSet;

#[derive(FromRow)]
pub(crate) struct PresenceRow {
    pub(crate) id: i64,
    pub(crate) kind: String,
    pub(crate) last_seen_at: Option<i64>,
    pub(crate) last_beat_at: Option<i64>,
}

/// Presence of the given Devices; ids may repeat and must not be empty.
pub(crate) async fn load(pool: &SqlitePool, device_ids: &[i64]) -> sqlx::Result<Vec<PresenceRow>> {
    let mut unique = HashSet::with_capacity(device_ids.len());
    let mut builder = QueryBuilder::<Sqlite>::new(
        "SELECT id, kind, last_seen_at, last_beat_at FROM devices WHERE id IN (",
    );
    {
        let mut separated = builder.separated(",");
        for id in device_ids.iter().copied().filter(|id| unique.insert(*id)) {
            separated.push_bind(id);
        }
    }
    builder.push(")");
    builder
        .build_query_as::<PresenceRow>()
        .fetch_all(pool)
        .await
}

pub(crate) async fn store_seen(
    pool: &SqlitePool,
    device_id: i64,
    last_seen_at: i64,
    last_beat_at: Option<i64>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE devices
         SET last_seen_at = ?, last_beat_at = COALESCE(?, last_beat_at)
         WHERE id = ?",
    )
    .bind(last_seen_at)
    .bind(last_beat_at)
    .bind(device_id)
    .execute(pool)
    .await?;
    Ok(())
}
