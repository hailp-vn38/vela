mod defaults;
mod detail;
mod headlines;

pub use headlines::{Headline, HeadlineTopic, Headlines};

use std::{path::Path, sync::Mutex, time::Duration};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{NewsError, NewsSettings, NewsSettingsPatch};

const SCHEMA_VERSION: i64 = 4;
const DEFAULT_RETENTION_DAYS: u32 = 90;
const DAY_SECONDS: i64 = 24 * 60 * 60;
const PAGE_SIZE: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsTopic {
    pub id: i64,
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopicInput {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TopicPatch {
    pub slug: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsSource {
    pub id: i64,
    pub name: String,
    pub rss_url: String,
    pub topic_id: i64,
    pub language: String,
    pub enabled: bool,
    pub translate: String,
    pub fetch_detail: bool,
    pub content_selector: Option<String>,
    pub created_at: i64,
    /// Articles whose full content is stored.
    pub details_ready: usize,
    /// Articles whose content was requested, whatever the outcome.
    pub details_attempted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewSource {
    pub name: String,
    pub rss_url: String,
    pub topic_id: i64,
    pub language: String,
    pub enabled: bool,
    pub translate: String,
    pub fetch_detail: bool,
    pub content_selector: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourcePatch {
    pub name: Option<String>,
    pub rss_url: Option<String>,
    pub topic_id: Option<i64>,
    pub language: Option<String>,
    pub enabled: Option<bool>,
    pub translate: Option<String>,
    pub fetch_detail: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_optional_optional")]
    pub content_selector: Option<Option<String>>,
}

fn deserialize_optional_optional<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArticleQuery {
    pub topic: Option<String>,
    pub source: Option<i64>,
    pub q: Option<String>,
    pub page: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArticleSummary {
    pub id: i64,
    pub source_id: i64,
    pub source_name: String,
    pub topic_slug: String,
    pub url: String,
    pub original_title: String,
    pub title: String,
    pub summary: String,
    pub published_at: Option<String>,
    pub discovered_at: i64,
    pub image_url: Option<String>,
    /// `pending`, `ready`, `partial`, `failed`, or `summary_only` when the source has no detail.
    pub detail_status: String,
    /// Why the last fetch failed: `blocked`, `timeout`, `empty`, `failed` or `http_<status>`.
    pub detail_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArticleDetail {
    #[serde(flatten)]
    pub article: ArticleSummary,
    pub markdown: String,
    pub markdown_translated_lang: Option<String>,
    /// The Markdown is the original and a translation can still be requested.
    pub translation_pending: bool,
    /// Summary written by the LLM in the target language, as Markdown.
    pub ai_summary: Option<String>,
}

pub(crate) struct ArticleMetadata {
    pub article: ArticleSummary,
    pub language: String,
    pub translate: String,
    pub fetch_detail: bool,
    pub content_selector: Option<String>,
    pub ai_summary: Option<String>,
}

pub(crate) struct CachedArticleDetail {
    pub markdown: String,
    pub markdown_translated: Option<String>,
    pub markdown_translated_lang: Option<String>,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArticlePage {
    pub items: Vec<ArticleSummary>,
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
}

pub(crate) struct ArticleInsert {
    pub source_id: i64,
    pub url: String,
    pub title: String,
    pub translated_title: Option<String>,
    pub translated_language: Option<String>,
    pub summary: String,
    pub published_at: Option<String>,
    pub discovered_at: i64,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RunStats {
    pub sources_succeeded: usize,
    pub sources_failed: usize,
    pub articles_found: usize,
    pub articles_added: usize,
    pub titles_translated: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunSummary {
    pub id: i64,
    pub trigger: String,
    pub status: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub stats: RunStats,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingTitle {
    pub id: i64,
    pub title: String,
}

pub(crate) struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    pub(crate) fn open(path: &Path, now: i64) -> Result<Self, NewsError> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(NewsError::SchemaVersion(version));
        }
        if version == 0 {
            let transaction = connection.transaction()?;
            transaction.execute_batch(SCHEMA)?;
            transaction.execute_batch(DELETED_ARTICLES_SCHEMA)?;
            transaction.execute_batch(detail::STATUS_SCHEMA)?;
            defaults::seed(&transaction, now)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            transaction.commit()?;
        } else if version < SCHEMA_VERSION {
            let transaction = connection.transaction()?;
            if version == 1 {
                transaction.execute_batch("ALTER TABLE articles ADD COLUMN image_url TEXT;")?;
            }
            if version < 3 {
                transaction.execute_batch(DELETED_ARTICLES_SCHEMA)?;
            }
            transaction.execute_batch(detail::STATUS_SCHEMA)?;
            transaction.execute_batch(detail::STATUS_FROM_CACHE)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            transaction.commit()?;
        }
        connection.execute(
            "UPDATE runs SET status = 'aborted', finished_at = ?1 WHERE status = 'running'",
            [now],
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub(crate) fn topics(&self) -> Result<Vec<NewsTopic>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut statement =
            connection.prepare("SELECT id, slug, name FROM topics ORDER BY slug")?;
        let rows = statement.query_map([], map_topic)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn add_topic(&self, input: TopicInput) -> Result<NewsTopic, NewsError> {
        validate_topic(&input.slug, &input.name)?;
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "INSERT INTO topics (slug, name) VALUES (?1, ?2)",
            params![input.slug.trim(), input.name.trim()],
        )?;
        topic_by_id(&connection, connection.last_insert_rowid())
    }

    pub(crate) fn update_topic(&self, id: i64, patch: TopicPatch) -> Result<NewsTopic, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut topic = topic_by_id(&connection, id)?;
        if let Some(slug) = patch.slug {
            topic.slug = slug;
        }
        if let Some(name) = patch.name {
            topic.name = name;
        }
        validate_topic(&topic.slug, &topic.name)?;
        connection.execute(
            "UPDATE topics SET slug = ?1, name = ?2 WHERE id = ?3",
            params![topic.slug.trim(), topic.name.trim(), id],
        )?;
        topic_by_id(&connection, id)
    }

    pub(crate) fn remove_topic(&self, id: i64) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM topics WHERE id = ?1)",
            [id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(NewsError::NotFound(format!("topic {id}")));
        }
        let in_use: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sources WHERE topic_id = ?1)",
            [id],
            |row| row.get(0),
        )?;
        if in_use {
            return Err(NewsError::Conflict("topic is used by a source".into()));
        }
        connection.execute("DELETE FROM topics WHERE id = ?1", [id])?;
        Ok(())
    }

    pub(crate) fn sources(&self) -> Result<Vec<NewsSource>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut statement = connection.prepare(&format!("{SELECT_SOURCES} ORDER BY name, id"))?;
        let rows = statement.query_map([], map_source)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn add_source(
        &self,
        input: NewSource,
        created_at: i64,
    ) -> Result<NewsSource, NewsError> {
        validate_source(&input.name, &input.language, &input.translate)?;
        let connection = self.connection.lock().expect("news database lock poisoned");
        ensure_topic(&connection, input.topic_id)?;
        connection.execute(
            "INSERT INTO sources
                (name, rss_url, topic_id, language, enabled, translate, fetch_detail, content_selector, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                input.name.trim(), input.rss_url, input.topic_id, input.language.trim(),
                input.enabled, input.translate, input.fetch_detail, input.content_selector, created_at
            ],
        )?;
        source_by_id(&connection, connection.last_insert_rowid())
    }

    pub(crate) fn update_source(
        &self,
        id: i64,
        patch: SourcePatch,
    ) -> Result<NewsSource, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut source = source_by_id(&connection, id)?;
        if let Some(name) = patch.name {
            source.name = name;
        }
        if let Some(rss_url) = patch.rss_url {
            source.rss_url = rss_url;
        }
        if let Some(topic_id) = patch.topic_id {
            source.topic_id = topic_id;
        }
        if let Some(language) = patch.language {
            source.language = language;
        }
        if let Some(enabled) = patch.enabled {
            source.enabled = enabled;
        }
        if let Some(translate) = patch.translate {
            source.translate = translate;
        }
        if let Some(fetch_detail) = patch.fetch_detail {
            source.fetch_detail = fetch_detail;
        }
        if let Some(content_selector) = patch.content_selector {
            source.content_selector = content_selector;
        }
        validate_source(&source.name, &source.language, &source.translate)?;
        ensure_topic(&connection, source.topic_id)?;
        connection.execute(
            "UPDATE sources SET name = ?1, rss_url = ?2, topic_id = ?3, language = ?4,
                    enabled = ?5, translate = ?6, fetch_detail = ?7, content_selector = ?8
             WHERE id = ?9",
            params![
                source.name.trim(),
                source.rss_url,
                source.topic_id,
                source.language.trim(),
                source.enabled,
                source.translate,
                source.fetch_detail,
                source.content_selector,
                id
            ],
        )?;
        source_by_id(&connection, id)
    }

    pub(crate) fn remove_source(&self, id: i64) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let removed = connection.execute("DELETE FROM sources WHERE id = ?1", [id])?;
        if removed == 0 {
            return Err(NewsError::NotFound(format!("source {id}")));
        }
        Ok(())
    }

    pub(crate) fn settings(&self) -> Result<NewsSettings, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        read_settings(&connection)
    }

    pub(crate) fn update_settings(
        &self,
        patch: NewsSettingsPatch,
    ) -> Result<NewsSettings, NewsError> {
        let mut connection = self.connection.lock().expect("news database lock poisoned");
        let mut settings = read_settings(&connection)?;
        if let Some(refresh_times) = patch.refresh_times {
            settings.refresh_times = refresh_times;
        }
        if let Some(timezone) = patch.timezone {
            settings.timezone = timezone;
        }
        if let Some(target_language) = patch.target_language {
            settings.target_language = target_language;
        }
        if let Some(llm_enabled) = patch.llm_enabled {
            settings.llm_enabled = llm_enabled;
        }
        if let Some(llm_provider) = patch.llm_provider {
            settings.llm_provider = llm_provider.trim().to_owned();
        }
        if let Some(retention_days) = patch.retention_days {
            settings.retention_days = retention_days;
        }
        validate_settings(&settings)?;
        let transaction = connection.transaction()?;
        write_settings(&transaction, &settings)?;
        transaction.commit()?;
        Ok(settings)
    }

    pub(crate) fn articles(
        &self,
        query: &ArticleQuery,
        target_language: &str,
    ) -> Result<ArticlePage, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let page = query.page.max(1);
        let offset = page
            .saturating_sub(1)
            .saturating_mul(PAGE_SIZE)
            .min(i64::MAX as usize) as i64;
        let q = query.q.as_deref().filter(|q| !q.is_empty());
        let total: i64 = connection.query_row(
            "SELECT COUNT(*) FROM articles a
             JOIN sources s ON s.id = a.source_id
             JOIN topics t ON t.id = s.topic_id
             WHERE (?1 IS NULL OR t.slug = ?1)
               AND (?2 IS NULL OR s.id = ?2)
               AND (?3 IS NULL OR a.title LIKE '%' || ?3 || '%'
                    OR (a.title_translated_lang = ?4 AND a.title_translated LIKE '%' || ?3 || '%'))",
            params![query.topic, query.source, q, target_language],
            |row| row.get(0),
        )?;
        let mut statement = connection.prepare(&format!(
            "SELECT a.id, a.source_id, s.name, t.slug, a.url_canon, a.title,
                    CASE WHEN a.title_translated_lang = ?4 THEN COALESCE(a.title_translated, a.title)
                         ELSE a.title END,
                    a.summary, a.published_at, a.discovered_at, a.image_url,
                    CASE WHEN s.fetch_detail THEN a.detail_status ELSE 'summary_only' END,
                    a.detail_error
             FROM articles a
             JOIN sources s ON s.id = a.source_id
             JOIN topics t ON t.id = s.topic_id
             WHERE (?1 IS NULL OR t.slug = ?1)
               AND (?2 IS NULL OR s.id = ?2)
               AND (?3 IS NULL OR a.title LIKE '%' || ?3 || '%'
                    OR (a.title_translated_lang = ?4 AND a.title_translated LIKE '%' || ?3 || '%'))
             ORDER BY {NEWEST_FIRST}
             LIMIT ?5 OFFSET ?6"
        ))?;
        let rows = statement.query_map(
            params![
                query.topic,
                query.source,
                q,
                target_language,
                PAGE_SIZE as i64,
                offset
            ],
            map_article,
        )?;
        Ok(ArticlePage {
            items: rows.collect::<Result<Vec<_>, _>>()?,
            page,
            page_size: PAGE_SIZE,
            total: total as usize,
        })
    }

    pub(crate) fn article_metadata(
        &self,
        id: i64,
        target_language: &str,
    ) -> Result<Option<ArticleMetadata>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection
            .query_row(
                "SELECT a.id, a.source_id, s.name, t.slug, a.url_canon, a.title,
                        CASE WHEN a.title_translated_lang = ?2 THEN COALESCE(a.title_translated, a.title)
                             ELSE a.title END,
                        a.summary, a.published_at, a.discovered_at, a.image_url,
                        CASE WHEN s.fetch_detail THEN a.detail_status ELSE 'summary_only' END,
                        a.detail_error,
                        s.language, s.translate, s.fetch_detail, s.content_selector,
                        CASE WHEN a.ai_summary_lang = ?2 THEN a.ai_summary END
                 FROM articles a
                 JOIN sources s ON s.id = a.source_id
                 JOIN topics t ON t.id = s.topic_id
                 WHERE a.id = ?1",
                params![id, target_language],
                |row| {
                    Ok(ArticleMetadata {
                        article: map_article(row)?,
                        language: row.get(13)?,
                        translate: row.get(14)?,
                        fetch_detail: row.get(15)?,
                        content_selector: row.get(16)?,
                        ai_summary: row.get(17)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn article_detail_cache(
        &self,
        id: i64,
    ) -> Result<Option<CachedArticleDetail>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection
            .query_row(
                "SELECT markdown, markdown_translated, markdown_translated_lang, fetched_at
                 FROM article_details WHERE article_id = ?1",
                [id],
                |row| {
                    Ok(CachedArticleDetail {
                        markdown: row.get(0)?,
                        markdown_translated: row.get(1)?,
                        markdown_translated_lang: row.get(2)?,
                        fetched_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn save_article_translation(
        &self,
        id: i64,
        markdown: &str,
        target_language: &str,
    ) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "UPDATE article_details
             SET markdown_translated = ?1, markdown_translated_lang = ?2
             WHERE article_id = ?3",
            params![markdown, target_language, id],
        )?;
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert_article(&self, article: ArticleInsert) -> Result<i64, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let (id, _) = insert_article(&connection, article)?;
        Ok(id)
    }

    pub(crate) fn insert_article_if_absent(
        &self,
        article: ArticleInsert,
    ) -> Result<bool, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let deleted: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM deleted_articles WHERE url_canon = ?1)",
            [&article.url],
            |row| row.get(0),
        )?;
        if deleted {
            return Ok(false);
        }
        let (_, inserted) = insert_article(&connection, article)?;
        Ok(inserted)
    }

    pub(crate) fn begin_run(&self, trigger: &str, now: i64) -> Result<i64, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "INSERT INTO runs (trigger, status, started_at, stats_json)
             VALUES (?1, 'running', ?2, '{}')",
            params![trigger, now],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub(crate) fn finish_run(
        &self,
        id: i64,
        status: &str,
        finished_at: i64,
        stats: &RunStats,
    ) -> Result<(), NewsError> {
        let stats_json = serde_json::to_string(stats)
            .map_err(|error| NewsError::InvalidInput(error.to_string()))?;
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "UPDATE runs SET status = ?1, finished_at = ?2, stats_json = ?3 WHERE id = ?4",
            params![status, finished_at, stats_json, id],
        )?;
        Ok(())
    }

    pub(crate) fn latest_run(&self) -> Result<Option<RunSummary>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection
            .query_row(
                "SELECT id, trigger, status, started_at, finished_at, stats_json
                 FROM runs ORDER BY id DESC LIMIT 1",
                [],
                |row| {
                    let stats_json: String = row.get(5)?;
                    let stats = serde_json::from_str(&stats_json).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            stats_json.len(),
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                    Ok(RunSummary {
                        id: row.get(0)?,
                        trigger: row.get(1)?,
                        status: row.get(2)?,
                        started_at: row.get(3)?,
                        finished_at: row.get(4)?,
                        stats,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn enabled_sources(&self) -> Result<Vec<NewsSource>, NewsError> {
        Ok(self
            .sources()?
            .into_iter()
            .filter(|source| source.enabled)
            .collect())
    }

    pub(crate) fn pending_titles(
        &self,
        target_language: &str,
    ) -> Result<Vec<PendingTitle>, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let mut statement = connection.prepare(
            "SELECT a.id, a.title FROM articles a
             JOIN sources s ON s.id = a.source_id
             WHERE s.enabled = 1 AND s.translate = 'auto'
               AND lower(s.language) != lower(?1)
               AND (a.title_translated IS NULL OR COALESCE(a.title_translated_lang, '') != ?1)
             ORDER BY a.id DESC",
        )?;
        let rows = statement.query_map([target_language], |row| {
            Ok(PendingTitle {
                id: row.get(0)?,
                title: row.get(1)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn update_title_translation(
        &self,
        id: i64,
        title: &str,
        target_language: &str,
    ) -> Result<(), NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection.execute(
            "UPDATE articles SET title_translated = ?1, title_translated_lang = ?2 WHERE id = ?3",
            params![title, target_language, id],
        )?;
        Ok(())
    }

    pub(crate) fn prune(&self, now: i64) -> Result<(), NewsError> {
        let mut connection = self.connection.lock().expect("news database lock poisoned");
        let retention_days = read_settings(&connection)?.retention_days;
        let cutoff = now.saturating_sub(i64::from(retention_days) * DAY_SECONDS);
        let transaction = connection.transaction()?;
        transaction.execute(
            "DELETE FROM article_details WHERE fetched_at < ?1",
            [now.saturating_sub(7 * DAY_SECONDS)],
        )?;
        transaction.execute(
            "UPDATE articles SET detail_status = 'pending'
             WHERE detail_status IN ('ready', 'partial')
               AND id NOT IN (SELECT article_id FROM article_details)",
            [],
        )?;
        // Feeds still list recently deleted articles; remember them so they are not added again.
        transaction.execute(
            "INSERT OR REPLACE INTO deleted_articles (url_canon, deleted_at)
             SELECT url_canon, ?1 FROM articles WHERE discovered_at < ?2",
            [now, cutoff],
        )?;
        transaction.execute("DELETE FROM articles WHERE discovered_at < ?1", [cutoff])?;
        transaction.execute(
            "DELETE FROM deleted_articles WHERE deleted_at < ?1",
            [now.saturating_sub(90 * DAY_SECONDS)],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

fn insert_article(
    connection: &Connection,
    article: ArticleInsert,
) -> Result<(i64, bool), NewsError> {
    let inserted = connection.execute(
            "INSERT INTO articles
                (source_id, url_canon, title, title_translated, title_translated_lang, summary, published_at, discovered_at, image_url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(url_canon) DO NOTHING",
            params![
                article.source_id,
                article.url,
                article.title,
                article.translated_title,
                article.translated_language,
                article.summary,
                article.published_at,
                article.discovered_at,
                article.image_url
            ],
        )?;
    let id = if inserted > 0 {
        connection.last_insert_rowid()
    } else {
        connection.query_row(
            "SELECT id FROM articles WHERE url_canon = ?1",
            [&article.url],
            |row| row.get(0),
        )?
    };
    Ok((id, inserted > 0))
}

fn map_topic(row: &rusqlite::Row<'_>) -> rusqlite::Result<NewsTopic> {
    Ok(NewsTopic {
        id: row.get(0)?,
        slug: row.get(1)?,
        name: row.get(2)?,
    })
}

fn topic_by_id(connection: &Connection, id: i64) -> Result<NewsTopic, NewsError> {
    connection
        .query_row(
            "SELECT id, slug, name FROM topics WHERE id = ?1",
            [id],
            map_topic,
        )
        .optional()?
        .ok_or_else(|| NewsError::NotFound(format!("topic {id}")))
}

/// When an article came out, in Unix seconds: feeds mix time zones, and some give no time at all.
const PUBLISHED_AT: &str =
    "MIN(COALESCE(unixepoch(a.published_at), a.discovered_at), a.discovered_at)";
const NEWEST_FIRST: &str =
    "MIN(COALESCE(unixepoch(a.published_at), a.discovered_at), a.discovered_at) DESC, a.id DESC";

const SELECT_SOURCES: &str = "
SELECT id, name, rss_url, topic_id, language, enabled, translate,
       fetch_detail, content_selector, created_at,
       (SELECT COUNT(*) FROM articles a
        WHERE a.source_id = sources.id AND a.detail_status = 'ready'),
       (SELECT COUNT(*) FROM articles a
        WHERE a.source_id = sources.id AND a.detail_status != 'pending')
FROM sources";

fn map_source(row: &rusqlite::Row<'_>) -> rusqlite::Result<NewsSource> {
    Ok(NewsSource {
        id: row.get(0)?,
        name: row.get(1)?,
        rss_url: row.get(2)?,
        topic_id: row.get(3)?,
        language: row.get(4)?,
        enabled: row.get(5)?,
        translate: row.get(6)?,
        fetch_detail: row.get(7)?,
        content_selector: row.get(8)?,
        created_at: row.get(9)?,
        details_ready: row.get::<_, i64>(10)? as usize,
        details_attempted: row.get::<_, i64>(11)? as usize,
    })
}

fn source_by_id(connection: &Connection, id: i64) -> Result<NewsSource, NewsError> {
    connection
        .query_row(&format!("{SELECT_SOURCES} WHERE id = ?1"), [id], map_source)
        .optional()?
        .ok_or_else(|| NewsError::NotFound(format!("source {id}")))
}

fn map_article(row: &rusqlite::Row<'_>) -> rusqlite::Result<ArticleSummary> {
    Ok(ArticleSummary {
        id: row.get(0)?,
        source_id: row.get(1)?,
        source_name: row.get(2)?,
        topic_slug: row.get(3)?,
        url: row.get(4)?,
        original_title: row.get(5)?,
        title: row.get(6)?,
        summary: row.get(7)?,
        published_at: row.get(8)?,
        discovered_at: row.get(9)?,
        image_url: row.get(10)?,
        detail_status: row.get(11)?,
        detail_error: row.get(12)?,
    })
}

fn ensure_topic(connection: &Connection, id: i64) -> Result<(), NewsError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM topics WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(NewsError::NotFound(format!("topic {id}")))
    }
}

fn validate_topic(slug: &str, name: &str) -> Result<(), NewsError> {
    if slug.trim().is_empty() || name.trim().is_empty() {
        return Err(NewsError::InvalidInput(
            "topic slug and name are required".into(),
        ));
    }
    Ok(())
}

fn validate_source(name: &str, language: &str, translate: &str) -> Result<(), NewsError> {
    if name.trim().is_empty() || language.trim().is_empty() {
        return Err(NewsError::InvalidInput(
            "source name and language are required".into(),
        ));
    }
    if !matches!(translate, "auto" | "off") {
        return Err(NewsError::InvalidInput(
            "translate must be auto or off".into(),
        ));
    }
    Ok(())
}

fn read_settings(connection: &Connection) -> Result<NewsSettings, NewsError> {
    let value = |key: &str| -> Result<String, NewsError> {
        Ok(
            connection.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })?,
        )
    };
    Ok(NewsSettings {
        refresh_times: serde_json::from_str(&value("refresh_times")?)
            .map_err(|error| NewsError::InvalidInput(error.to_string()))?,
        timezone: value("timezone")?,
        target_language: value("target_language")?,
        llm_enabled: value("llm_enabled")? == "true",
        // Databases created before this setting existed have no row: use the host default.
        llm_provider: connection
            .query_row(
                "SELECT value FROM settings WHERE key = 'llm_provider'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default(),
        // Same for the retention: keep the default until the user picks one.
        retention_days: connection
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'retention_days'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(DEFAULT_RETENTION_DAYS),
    })
}

fn write_settings(connection: &Connection, settings: &NewsSettings) -> Result<(), NewsError> {
    let refresh_times = serde_json::to_string(&settings.refresh_times)
        .map_err(|error| NewsError::InvalidInput(error.to_string()))?;
    for (key, value) in [
        ("refresh_times", refresh_times),
        ("timezone", settings.timezone.clone()),
        ("target_language", settings.target_language.clone()),
        ("llm_enabled", settings.llm_enabled.to_string()),
        ("llm_provider", settings.llm_provider.clone()),
        ("retention_days", settings.retention_days.to_string()),
    ] {
        connection.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
    }
    Ok(())
}

fn validate_settings(settings: &NewsSettings) -> Result<(), NewsError> {
    if settings.refresh_times.is_empty()
        || settings.refresh_times.iter().any(|time| {
            let Some((hour, minute)) = time.split_once(':') else {
                return true;
            };
            hour.len() != 2
                || minute.len() != 2
                || hour.parse::<u8>().map_or(true, |hour| hour > 23)
                || minute.parse::<u8>().map_or(true, |minute| minute > 59)
        })
    {
        return Err(NewsError::InvalidInput(
            "refresh_times must contain valid HH:MM values".into(),
        ));
    }
    if jiff::tz::TimeZone::get(&settings.timezone).is_err() {
        return Err(NewsError::InvalidInput(
            "timezone must be a valid IANA timezone".into(),
        ));
    }
    if settings.target_language.trim().is_empty() {
        return Err(NewsError::InvalidInput(
            "target_language is required".into(),
        ));
    }
    if !matches!(settings.retention_days, 1..=7 | DEFAULT_RETENTION_DAYS) {
        return Err(NewsError::InvalidInput(
            "retention_days must be 1 to 7, or 90".into(),
        ));
    }
    Ok(())
}

const DELETED_ARTICLES_SCHEMA: &str = "
CREATE TABLE deleted_articles (
    url_canon TEXT PRIMARY KEY,
    deleted_at INTEGER NOT NULL
);
";

const SCHEMA: &str = "
CREATE TABLE topics (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL
);
CREATE TABLE sources (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    rss_url TEXT NOT NULL UNIQUE,
    topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE RESTRICT,
    language TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    translate TEXT NOT NULL DEFAULT 'auto' CHECK (translate IN ('auto', 'off')),
    fetch_detail INTEGER NOT NULL DEFAULT 1,
    content_selector TEXT,
    created_at INTEGER NOT NULL
);
CREATE TABLE articles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    url_canon TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    title_translated TEXT,
    title_translated_lang TEXT,
    summary TEXT NOT NULL DEFAULT '',
    published_at TEXT,
    discovered_at INTEGER NOT NULL,
    image_url TEXT
);
CREATE TABLE article_details (
    article_id INTEGER PRIMARY KEY REFERENCES articles(id) ON DELETE CASCADE,
    markdown TEXT NOT NULL,
    markdown_translated TEXT,
    markdown_translated_lang TEXT,
    fetched_at INTEGER NOT NULL
);
CREATE TABLE runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    trigger TEXT NOT NULL CHECK (trigger IN ('schedule', 'manual')),
    status TEXT NOT NULL CHECK (status IN ('running', 'done', 'aborted')),
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    stats_json TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE INDEX articles_source_discovered ON articles(source_id, discovered_at DESC);
CREATE INDEX articles_translation_language ON articles(title_translated_lang);
";
