//! Review state of ingested Wiki sources (ADR 0178). Every change of state goes through here.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool, sqlite::SqliteRow};

/// Repairs the auto-flow tries on its own before it asks a person.
pub(crate) const MAX_REPAIRS: i64 = 1;
/// Review Tasks in a row that end without a verdict before a person is asked.
pub(crate) const MAX_REVIEW_ATTEMPTS: i64 = 2;

pub(crate) const PENDING: &str = "pending";
pub(crate) const REPAIR: &str = "repair";
pub(crate) const PASSED: &str = "passed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FindingKind {
    /// The source says it, the Wiki does not. The quote is from the source.
    Missing,
    /// The page contradicts the source or says what the source does not. The quote is from the page.
    Wrong,
    /// Right content on the wrong page or about the wrong subject. The quote is from the page.
    Misplaced,
    /// Disagrees with another source and no page says so. The quote is from the page.
    Contradiction,
}

impl FindingKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Wrong => "wrong",
            Self::Misplaced => "misplaced",
            Self::Contradiction => "contradiction",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Finding {
    pub kind: FindingKind,
    /// `wiki/...` page the finding is about.
    pub page: String,
    pub quote: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct WikiReview {
    pub source_rel_path: String,
    pub state: String,
    pub repairs: i64,
    pub sections_total: Option<i64>,
    pub sections_covered: Option<i64>,
    pub findings: Vec<Finding>,
    pub updated_at_ms: i64,
}

#[derive(Clone)]
pub(crate) struct WikiReviews {
    pool: SqlitePool,
}

const SELECT: &str = "SELECT source_rel_path, state, repairs, sections_total, sections_covered,
    findings, updated_at_ms FROM wiki_reviews ";

fn review(row: &SqliteRow) -> WikiReview {
    WikiReview {
        source_rel_path: row.get("source_rel_path"),
        state: row.get("state"),
        repairs: row.get("repairs"),
        sections_total: row.get("sections_total"),
        sections_covered: row.get("sections_covered"),
        findings: serde_json::from_str(row.get("findings")).unwrap_or_default(),
        updated_at_ms: row.get("updated_at_ms"),
    }
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

impl WikiReviews {
    pub(crate) fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// `source` is about to be ingested, so it needs a review afterwards. For unchanged content
    /// the repair already spent and a person's acceptance both stay, unless `restart`.
    pub(crate) async fn queue(
        &self,
        source: &str,
        hash: &str,
        restart: bool,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO wiki_reviews(source_rel_path, source_hash, state, updated_at_ms)
             VALUES (?1, ?2, 'pending', ?4)
             ON CONFLICT(source_rel_path) DO UPDATE SET
                source_hash = excluded.source_hash,
                state = 'pending',
                repairs = CASE WHEN ?3 OR source_hash <> excluded.source_hash
                               THEN 0 ELSE repairs END,
                attempts = 0, sections_total = NULL, sections_covered = NULL,
                findings = '[]', notified = 0, updated_at_ms = excluded.updated_at_ms
             WHERE ?3 OR source_hash <> excluded.source_hash OR state <> 'accepted'",
        )
        .bind(source)
        .bind(hash)
        .bind(restart)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn get(&self, source: &str) -> Result<Option<WikiReview>, sqlx::Error> {
        let row = sqlx::query(&format!("{SELECT} WHERE source_rel_path = ?1"))
            .bind(source)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(review))
    }

    /// Reviews waiting for a Task: a review or a repair.
    pub(crate) async fn open(&self) -> Result<Vec<WikiReview>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE state IN ('pending', 'repair') ORDER BY source_rel_path"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(review).collect())
    }

    /// Reviews only a person can settle, newest first.
    pub(crate) async fn needing_attention(&self) -> Result<Vec<WikiReview>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE state = 'needs_attention' ORDER BY updated_at_ms DESC, source_rel_path"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(review).collect())
    }

    /// Records the reviewer's verdict. `None`: `source` is not waiting for one.
    pub(crate) async fn submit(
        &self,
        source: &str,
        sections: (i64, i64),
        findings: &[Finding],
    ) -> Result<Option<String>, sqlx::Error> {
        let (covered, total) = sections;
        sqlx::query_scalar(
            "UPDATE wiki_reviews SET
                state = CASE WHEN ?2 THEN 'passed'
                             WHEN repairs < ?3 THEN 'repair'
                             ELSE 'needs_attention' END,
                sections_covered = ?4, sections_total = ?5, findings = ?6,
                attempts = 0, notified = 0, updated_at_ms = ?7
             WHERE source_rel_path = ?1 AND state = 'pending' RETURNING state",
        )
        .bind(source)
        .bind(findings.is_empty())
        .bind(MAX_REPAIRS)
        .bind(covered)
        .bind(total)
        .bind(serde_json::to_string(findings).unwrap_or_else(|_| "[]".to_owned()))
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await
    }

    /// A review Task ended. When it left no verdict, that counts as an attempt.
    pub(crate) async fn review_ended(&self, source: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE wiki_reviews SET
                attempts = attempts + 1,
                state = CASE WHEN attempts + 1 >= ?2 THEN 'needs_attention' ELSE state END,
                updated_at_ms = ?3
             WHERE source_rel_path = ?1 AND state = 'pending'",
        )
        .bind(source)
        .bind(MAX_REVIEW_ATTEMPTS)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A repair Task is about to start: afterwards the source is reviewed again. Recorded first,
    /// so a restart does not repair twice. The findings stay for the second review to check.
    pub(crate) async fn repair_started(&self, source: &str) -> Result<(), sqlx::Error> {
        self.move_state(source, REPAIR, PENDING, 1).await
    }

    /// The repair Task did not run (provider fault, or it could not be created).
    pub(crate) async fn repair_undone(&self, source: &str) -> Result<(), sqlx::Error> {
        self.move_state(source, PENDING, REPAIR, -1).await
    }

    async fn move_state(
        &self,
        source: &str,
        from: &str,
        to: &str,
        repairs: i64,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE wiki_reviews SET state = ?3, repairs = repairs + ?4, attempts = 0,
                updated_at_ms = ?5
             WHERE source_rel_path = ?1 AND state = ?2",
        )
        .bind(source)
        .bind(from)
        .bind(to)
        .bind(repairs)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A person accepts the pages as they are. `false`: nothing was waiting for them.
    pub(crate) async fn accept(&self, source: &str) -> Result<bool, sqlx::Error> {
        let done = sqlx::query(
            "UPDATE wiki_reviews SET state = 'accepted', updated_at_ms = ?2
             WHERE source_rel_path = ?1 AND state = 'needs_attention'",
        )
        .bind(source)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// A person wants another round: repair the findings, or review again when there are none.
    /// Either way the next failure comes back to them. `false`: nothing was waiting.
    pub(crate) async fn reject(&self, source: &str) -> Result<bool, sqlx::Error> {
        let done = sqlx::query(
            "UPDATE wiki_reviews SET
                state = CASE WHEN findings = '[]' THEN 'pending' ELSE 'repair' END,
                repairs = 0, attempts = 0, notified = 0, updated_at_ms = ?2
             WHERE source_rel_path = ?1 AND state = 'needs_attention'",
        )
        .bind(source)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    pub(crate) async fn unnotified(&self) -> Result<Vec<WikiReview>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "{SELECT} WHERE state = 'needs_attention' AND notified = 0 ORDER BY source_rel_path"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(review).collect())
    }

    pub(crate) async fn mark_notified(&self, source: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE wiki_reviews SET notified = 1 WHERE source_rel_path = ?1")
            .bind(source)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
