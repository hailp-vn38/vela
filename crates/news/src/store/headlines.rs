//! The few newest articles of each topic, picked for a Device screen.

use serde::Serialize;

use super::{NEWEST_FIRST, PUBLISHED_AT, Store, map_topic};
use crate::NewsError;

const PER_TOPIC: usize = 8;
/// Counted back from the latest discovery. Taking turns between sources would otherwise pull up
/// old articles of a source that rarely publishes.
const WINDOW_SECONDS: i64 = 2 * 24 * 60 * 60;
/// Longest summary, in characters; the screen shows about 250 and speech accepts 1024.
const SUMMARY_MAX: usize = 320;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Headlines {
    /// When the last completed run finished, in Unix seconds.
    pub fetched_at: Option<i64>,
    /// In the order the topics were created; topics without articles are left out.
    pub topics: Vec<HeadlineTopic>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HeadlineTopic {
    pub slug: String,
    pub name: String,
    /// Newest first, sources taking turns.
    pub items: Vec<Headline>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Headline {
    pub id: i64,
    pub title: String,
    /// Plain text to show or read aloud; empty when none exists in the target language.
    pub summary: String,
    pub source: String,
    /// Unix seconds.
    pub published_at: i64,
    pub discovered_at: i64,
    pub has_image: bool,
}

impl Store {
    pub(crate) fn headlines(&self, target_language: &str) -> Result<Headlines, NewsError> {
        let connection = self.connection.lock().expect("news database lock poisoned");
        let fetched_at = connection.query_row(
            "SELECT MAX(finished_at) FROM runs WHERE status = 'done'",
            [],
            |row| row.get(0),
        )?;
        let topics = connection
            .prepare("SELECT id, slug, name FROM topics ORDER BY id")?
            .query_map([], map_topic)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection.prepare(&format!(
            "SELECT id, title, summary, ai_summary, source, published, discovered_at, has_image
             FROM (
                SELECT a.id,
                       CASE WHEN a.title_translated_lang = ?2
                            THEN COALESCE(a.title_translated, a.title) ELSE a.title END AS title,
                       CASE WHEN s.translate = 'off' OR lower(s.language) = lower(?2)
                            THEN a.summary END AS summary,
                       CASE WHEN a.ai_summary_lang = ?2 THEN a.ai_summary END AS ai_summary,
                       s.name AS source, {PUBLISHED_AT} AS published, a.discovered_at,
                       a.image_url IS NOT NULL AS has_image,
                       ROW_NUMBER() OVER (PARTITION BY s.id ORDER BY {NEWEST_FIRST}) AS turn
                FROM articles a JOIN sources s ON s.id = a.source_id
                WHERE s.enabled = 1 AND s.topic_id = ?1
                  AND {PUBLISHED_AT} >= (SELECT MAX(discovered_at) FROM articles) - ?3
             )
             ORDER BY turn, published DESC, id DESC LIMIT ?4"
        ))?;
        let mut picked = Vec::new();
        for topic in topics {
            let items = statement
                .query_map(
                    rusqlite::params![topic.id, target_language, WINDOW_SECONDS, PER_TOPIC as i64],
                    |row| {
                        let own: Option<String> = row.get(2)?;
                        let written: Option<String> = row.get(3)?;
                        Ok(Headline {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            summary: own
                                .or_else(|| written.as_deref().map(lead))
                                .map(|text| shorten(&text))
                                .unwrap_or_default(),
                            source: row.get(4)?,
                            published_at: row.get(5)?,
                            discovered_at: row.get(6)?,
                            has_image: row.get(7)?,
                        })
                    },
                )?
                .collect::<Result<Vec<_>, _>>()?;
            if !items.is_empty() {
                picked.push(HeadlineTopic {
                    slug: topic.slug,
                    name: topic.name,
                    items,
                });
            }
        }
        Ok(Headlines {
            fetched_at,
            topics: picked,
        })
    }

    pub(crate) fn image_url(&self, id: i64) -> Result<Option<String>, NewsError> {
        use rusqlite::OptionalExtension;
        let connection = self.connection.lock().expect("news database lock poisoned");
        connection
            .query_row(
                "SELECT image_url FROM articles WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| NewsError::NotFound(format!("article {id}")))
    }
}

/// The opening paragraph of a Markdown summary, as plain text.
fn lead(markdown: &str) -> String {
    markdown
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or_default()
        .trim_start_matches(['-', '*', ' '])
        .replace(['*', '`'], "")
}

/// Cuts at the last sentence that fits, or at a word when the first sentence is too long.
fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((limit, _)) = text.char_indices().nth(SUMMARY_MAX) else {
        return text;
    };
    let head = &text[..limit];
    if let Some(end) = [". ", "! ", "? "]
        .iter()
        .filter_map(|mark| head.rfind(mark))
        .max()
    {
        return head[..=end].to_owned();
    }
    let end = head.rfind(' ').unwrap_or(limit);
    format!("{}…", head[..end].trim_end_matches([',', ';', ':']))
}

#[cfg(test)]
mod tests {
    use super::{SUMMARY_MAX, Store, lead, shorten};
    use crate::store::ArticleInsert;

    const NOW: i64 = 1_700_000_000;

    /// `published` is written with the time zone its feed uses.
    fn add(store: &Store, source_id: i64, name: &str, published: Option<&str>) -> i64 {
        store
            .insert_article(ArticleInsert {
                source_id,
                url: format!("https://example.com/{source_id}/{name}"),
                title: name.into(),
                translated_title: None,
                translated_language: None,
                summary: format!("{name}."),
                published_at: published.map(str::to_owned),
                discovered_at: NOW,
                image_url: None,
            })
            .unwrap()
    }

    fn titles(store: &Store, language: &str) -> Vec<String> {
        let topics = store.headlines(language).unwrap().topics;
        assert_eq!(topics.len(), 1, "topics without articles are left out");
        topics[0]
            .items
            .iter()
            .map(|item| item.title.clone())
            .collect()
    }

    /// Two sources of one topic.
    fn open() -> (tempfile::TempDir, Store, i64, i64) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("news.sqlite"), NOW).unwrap();
        let sources = store.sources().unwrap();
        let first = &sources[0];
        let second = sources[1..]
            .iter()
            .find(|source| source.topic_id == first.topic_id)
            .unwrap();
        let ids = (first.id, second.id);
        (directory, store, ids.0, ids.1)
    }

    #[test]
    fn times_are_compared_across_zones_and_a_missing_time_is_the_discovery() {
        let (_directory, store, source, _) = open();
        // NOW is 2023-11-14 22:13:20 UTC.
        add(&store, source, "noon", Some("2023-11-14T19:00:00+07:00"));
        add(&store, source, "evening", Some("2023-11-14T18:00:00+00:00"));
        add(&store, source, "untimed", None);
        assert_eq!(titles(&store, "vi"), ["untimed", "evening", "noon"]);
        let page = store.articles(&Default::default(), "vi").unwrap();
        let listed: Vec<_> = page.items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(listed, ["untimed", "evening", "noon"]);
    }

    #[test]
    fn sources_take_turns_and_a_topic_is_bounded() {
        let (_directory, store, busy, quiet) = open();
        for index in 0..20 {
            add(&store, busy, &format!("busy {index:02}"), None);
        }
        add(&store, quiet, "quiet", Some("2023-11-14T10:00:00+00:00"));
        add(
            &store,
            quiet,
            "last week",
            Some("2023-11-08T10:00:00+00:00"),
        );
        let titles = titles(&store, "vi");
        assert_eq!(titles.len(), 8);
        assert_eq!(titles[..3], ["busy 19", "quiet", "busy 18"]);
        assert!(!titles.contains(&"last week".to_owned()));
    }

    #[test]
    fn foreign_articles_show_only_a_summary_in_the_target_language() {
        let (_directory, store, source, _) = open();
        let id = add(&store, source, "story", None);
        let own = store.sources().unwrap();
        let own = &own.iter().find(|item| item.id == source).unwrap().language;
        let summary = |language: &str| {
            store.headlines(language).unwrap().topics[0].items[0]
                .summary
                .clone()
        };
        assert_eq!(summary(own), "story.");
        assert_eq!(summary("fr"), "");
        store
            .save_ai_summary(id, "### Titre\n\nUn **résumé**.", "fr")
            .unwrap();
        assert_eq!(summary("fr"), "Un résumé.");
    }

    #[test]
    fn lead_skips_headings_and_markup() {
        assert_eq!(
            lead("### Tóm tắt\n\n**Mỹ** áp `lệnh` mới.\n\n- Ý khác"),
            "Mỹ áp lệnh mới."
        );
        assert_eq!(lead("- Ý đầu\n- Ý hai"), "Ý đầu");
        assert_eq!(lead(""), "");
    }

    #[test]
    fn long_text_ends_at_a_sentence_or_a_word() {
        let sentence = format!("{}.", "chữ ".repeat(50).trim_end());
        assert_eq!(shorten(&format!("{sentence} {sentence}")), sentence);
        let words = shorten(&"chữ ".repeat(200));
        assert!(words.ends_with("chữ…") && words.chars().count() <= SUMMARY_MAX + 1);
        assert_eq!(shorten(" ngắn \n gọn "), "ngắn gọn");
    }
}
