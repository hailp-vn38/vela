//! Outcome of fetching each article's content, and the LLM summaries built from it.

use rusqlite::params;

use super::Store;
use crate::NewsError;

const MAX_FETCH_ATTEMPTS: i64 = 3;

pub(super) const STATUS_SCHEMA: &str = "
ALTER TABLE articles ADD COLUMN detail_status TEXT NOT NULL DEFAULT 'pending'
    CHECK (detail_status IN ('pending', 'ready', 'partial', 'failed'));
ALTER TABLE articles ADD COLUMN detail_error TEXT;
ALTER TABLE articles ADD COLUMN detail_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE articles ADD COLUMN ai_summary TEXT;
ALTER TABLE articles ADD COLUMN ai_summary_lang TEXT;
";

/// Databases from before the status existed may already hold fetched articles.
pub(super) const STATUS_FROM_CACHE: &str = "
UPDATE articles SET detail_status =
    (SELECT CASE WHEN length(d.markdown) >= 1500 THEN 'ready' ELSE 'partial' END
     FROM article_details d WHERE d.article_id = articles.id)
WHERE id IN (SELECT article_id FROM article_details);
";

impl Store {
    /// `complete` is false when the page may hold only part of the article.
    pub(crate) fn save_article_detail(
        &self,
        id: i64,
        markdown: &str,
        complete: bool,
        fetched_at: i64,
    ) -> Result<(), NewsError> {
        let mut connection = self.connection.lock().expect("news database lock poisoned");
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO article_details (article_id, markdown, fetched_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(article_id) DO UPDATE SET
                markdown = excluded.markdown,
                markdown_translated = NULL,
                markdown_translated_lang = NULL,
                fetched_at = excluded.fetched_at",
            params![id, markdown, fetched_at],
        )?;
        transaction.execute(
            "UPDATE articles SET detail_status = ?1, detail_error = NULL, detail_attempts = 0
             WHERE id = ?2",
            params![if complete { "ready" } else { "partial" }, id],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn save_detail_failure(&self, id: i64, error: &str) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "UPDATE articles SET detail_status = 'failed', detail_error = ?1,
                    detail_attempts = detail_attempts + 1
             WHERE id = ?2",
            params![error, id],
        )?;
        Ok(())
    }

    /// Articles to fetch ahead of reading, newest first.
    pub(crate) fn pending_details(&self, discovered_since: i64) -> Result<Vec<i64>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut statement = connection.prepare(
            "SELECT a.id FROM articles a
             JOIN sources s ON s.id = a.source_id
             WHERE s.enabled = 1 AND s.fetch_detail = 1 AND a.discovered_at >= ?1
               AND (a.detail_status = 'pending'
                    OR (a.detail_status = 'failed' AND a.detail_attempts < ?2))
             ORDER BY COALESCE(a.published_at, '') DESC, a.discovered_at DESC, a.id DESC",
        )?;
        let rows = statement.query_map([discovered_since, MAX_FETCH_ATTEMPTS], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Fully fetched articles in another language without a summary in `target_language`.
    pub(crate) fn pending_summaries(&self, target_language: &str) -> Result<Vec<i64>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut statement = connection.prepare(
            "SELECT a.id FROM articles a
             JOIN sources s ON s.id = a.source_id
             JOIN article_details d ON d.article_id = a.id
             WHERE s.enabled = 1 AND s.fetch_detail = 1 AND s.translate = 'auto'
               AND lower(s.language) != lower(?1)
               AND a.detail_status = 'ready'
               AND (a.ai_summary IS NULL OR COALESCE(a.ai_summary_lang, '') != ?1)
             ORDER BY COALESCE(a.published_at, '') DESC, a.discovered_at DESC, a.id DESC",
        )?;
        let rows = statement.query_map([target_language], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn save_ai_summary(
        &self,
        id: i64,
        summary: &str,
        target_language: &str,
    ) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "UPDATE articles SET ai_summary = ?1, ai_summary_lang = ?2 WHERE id = ?3",
            params![summary, target_language, id],
        )?;
        Ok(())
    }
}
