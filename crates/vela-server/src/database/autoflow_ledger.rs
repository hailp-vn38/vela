//! Durable collection bookkeeping owned by the server database.

use jiff::Timestamp;
use sqlx::{Row, SqlitePool};

#[derive(Clone)]
pub(crate) struct CollectionLedger {
    pool: SqlitePool,
}

fn now_ms() -> i64 {
    Timestamp::now().as_millisecond()
}

impl CollectionLedger {
    pub(crate) fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub(crate) async fn defer_for_video(&self, video_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO deferred_wiki_ingest(video_id, source_rel_path, updated_at_ms)
             VALUES (?1, NULL, ?2)
             ON CONFLICT(video_id) DO UPDATE SET updated_at_ms = excluded.updated_at_ms",
        )
        .bind(video_id)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn record_deferred_source_path(
        &self,
        video_id: &str,
        source_rel_path: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE deferred_wiki_ingest SET source_rel_path = ?1, updated_at_ms = ?2
             WHERE video_id = ?3",
        )
        .bind(source_rel_path)
        .bind(now_ms())
        .bind(video_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn resume_for_video(&self, video_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM deferred_wiki_ingest WHERE video_id = ?1")
            .bind(video_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(crate) async fn resume_for_source_path(
        &self,
        source_rel_path: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM deferred_wiki_ingest WHERE source_rel_path = ?1")
            .bind(source_rel_path)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub(crate) async fn is_deferred(&self, video_id: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM deferred_wiki_ingest WHERE video_id = ?1)")
            .bind(video_id)
            .fetch_one(&self.pool)
            .await
    }

    pub(crate) async fn deferred_video_ids(&self) -> Result<Vec<String>, sqlx::Error> {
        let rows = sqlx::query("SELECT video_id FROM deferred_wiki_ingest ORDER BY video_id")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(|row| row.get("video_id")).collect())
    }

    pub(crate) async fn deferred_paths(&self) -> Result<Vec<String>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT source_rel_path FROM deferred_wiki_ingest
             WHERE source_rel_path IS NOT NULL ORDER BY source_rel_path",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(|row| row.get("source_rel_path")).collect())
    }

    /// An operator released `source_rel_path` from quarantine: attempts before now stop counting.
    pub(crate) async fn release_source(&self, source_rel_path: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO autoflow_released_sources(source_rel_path, released_at_ms)
             VALUES (?1, ?2)
             ON CONFLICT(source_rel_path) DO UPDATE SET released_at_ms = excluded.released_at_ms",
        )
        .bind(source_rel_path)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn released_at_ms(
        &self,
        source_rel_path: &str,
    ) -> Result<Option<i64>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT released_at_ms FROM autoflow_released_sources WHERE source_rel_path = ?1",
        )
        .bind(source_rel_path)
        .fetch_optional(&self.pool)
        .await
    }
}

pub(crate) const ITEM_SAVED: &str = "saved";
pub(crate) const ITEM_DUPLICATE: &str = "duplicate";
pub(crate) const ITEM_NO_TRANSCRIPT: &str = "no_transcript";
pub(crate) const ITEM_FAILED: &str = "failed";

/// Một video trong sổ theo dõi của playlist.
#[derive(Debug, Clone)]
pub(crate) struct CollectionItemRow {
    pub item_id: String,
    pub position: i64,
    pub title: String,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
}

impl CollectionLedger {
    /// Ghi nhận danh sách video của playlist. Video đã có giữ nguyên trạng thái và số lần thử.
    pub(crate) async fn upsert_collection_items(
        &self,
        collection_key: &str,
        items: &[(String, String)],
    ) -> Result<(), sqlx::Error> {
        let now = now_ms();
        let mut tx = self.pool.begin().await?;
        for (index, (item_id, title)) in items.iter().enumerate() {
            sqlx::query(
                "INSERT INTO collection_items
                    (collection_key, item_id, position, title, status, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, 'pending', ?5)
                 ON CONFLICT (collection_key, item_id) DO UPDATE SET
                    position = excluded.position, title = excluded.title",
            )
            .bind(collection_key)
            .bind(item_id)
            .bind(index as i64 + 1)
            .bind(title)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Cập nhật kết quả của một video ở mọi playlist chứa nó. Chỉ lỗi `failed` mới tăng số lần thử.
    pub(crate) async fn record_collection_outcome(
        &self,
        item_id: &str,
        status: &str,
        source_path: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE collection_items SET
                status = ?1,
                source_path = COALESCE(?2, source_path),
                last_error = ?3,
                attempts = attempts + CASE WHEN ?1 = 'failed' THEN 1 ELSE 0 END,
                updated_at_ms = ?4
             WHERE item_id = ?5",
        )
        .bind(status)
        .bind(source_path)
        .bind(error)
        .bind(now_ms())
        .bind(item_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn list_collection_items(
        &self,
        collection_key: &str,
    ) -> Result<Vec<CollectionItemRow>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT item_id, position, title, status, attempts, last_error
             FROM collection_items WHERE collection_key = ?1 ORDER BY position ASC",
        )
        .bind(collection_key)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| CollectionItemRow {
                item_id: r.get("item_id"),
                position: r.get("position"),
                title: r.get("title"),
                status: r.get("status"),
                attempts: r.get("attempts"),
                last_error: r.get("last_error"),
            })
            .collect())
    }

    /// Tiêu đề và playlist đã biết của một video, dùng được cả sau khi process khởi động lại.
    pub(crate) async fn collection_item_identity(
        &self,
        item_id: &str,
    ) -> Result<Option<(String, String, i64)>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT title, collection_key, position FROM collection_items
             WHERE item_id = ?1 ORDER BY updated_at_ms DESC LIMIT 1",
        )
        .bind(item_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| (r.get("title"), r.get("collection_key"), r.get("position"))))
    }
}
