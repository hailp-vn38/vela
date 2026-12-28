use news::{
    ArticleQuery, NewSource, News, NewsConfig, NewsSettingsPatch, Ports, SourcePatch, TopicInput,
    TopicPatch, test_support::FakePages,
};
use std::sync::Arc;
use tempfile::TempDir;

fn open(directory: &TempDir, allow_private_hosts: bool) -> News {
    News::open(
        NewsConfig::new(directory.path().join("news/news.sqlite"))
            .with_allow_private_hosts(allow_private_hosts),
        Ports {
            pages: Arc::new(FakePages::default()),
            llm: None,
        },
    )
    .unwrap()
}

#[test]
fn new_database_has_default_topics_sources_and_settings() {
    let directory = tempfile::tempdir().unwrap();
    let news = open(&directory, false);
    assert!(directory.path().join("news/news.sqlite").is_file());

    let topics = news.topics().list().unwrap();
    assert_eq!(topics.len(), 4);
    assert!(topics.iter().any(|topic| topic.slug == "technology"));
    assert!(topics.iter().any(|topic| topic.slug == "finance"));
    assert!(topics.iter().any(|topic| topic.slug == "world_politics"));
    assert!(topics.iter().any(|topic| topic.slug == "vietnam"));

    let sources = news.sources().list().unwrap();
    assert_eq!(sources.len(), 14);
    assert!(
        sources
            .iter()
            .any(|source| source.name == "The Guardian – World")
    );
    assert!(
        !sources
            .iter()
            .find(|source| source.name.starts_with("Công báo"))
            .unwrap()
            .fetch_detail
    );

    let settings = news.settings().unwrap();
    assert_eq!(settings.timezone, "Asia/Ho_Chi_Minh");
    assert_eq!(settings.refresh_times, ["07:00", "19:00"]);
}

#[tokio::test]
async fn source_and_topic_crud_preserve_user_changes_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let news = open(&directory, false);
    let topic = news
        .topics()
        .add(TopicInput {
            slug: "science-test".into(),
            name: "Science Test".into(),
        })
        .unwrap();
    let source = news
        .sources()
        .add(NewSource {
            name: "Test feed".into(),
            rss_url: "https://1.1.1.1/feed.xml".into(),
            topic_id: topic.id,
            language: "en".into(),
            enabled: true,
            translate: "auto".into(),
            fetch_detail: true,
            content_selector: Some(".body".into()),
        })
        .await
        .unwrap();

    let updated = news
        .sources()
        .update(
            source.id,
            SourcePatch {
                name: Some("Updated feed".into()),
                content_selector: Some(Some("article".into())),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.name, "Updated feed");
    assert_eq!(updated.content_selector.as_deref(), Some("article"));

    let topic = news
        .topics()
        .update(
            topic.id,
            TopicPatch {
                name: Some("Updated science".into()),
                ..TopicPatch::default()
            },
        )
        .unwrap();
    assert_eq!(topic.name, "Updated science");

    let removed_default = news.sources().list().unwrap().into_iter().next().unwrap();
    news.sources().remove(removed_default.id).unwrap();
    drop(news);

    let reopened = open(&directory, false);
    let sources = reopened.sources().list().unwrap();
    assert_eq!(sources.len(), 14);
    assert!(sources.iter().any(|source| source.name == "Updated feed"));
    assert!(
        !sources
            .iter()
            .any(|source| source.name == removed_default.name)
    );
    assert!(
        reopened
            .topics()
            .list()
            .unwrap()
            .iter()
            .any(|topic| topic.slug == "science-test" && topic.name == "Updated science")
    );
    reopened.sources().remove(source.id).unwrap();
    reopened.topics().remove(topic.id).unwrap();
}

#[test]
fn settings_update_and_defaults_survive_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let news = open(&directory, false);
    let updated = news
        .update_settings(NewsSettingsPatch {
            refresh_times: Some(vec!["06:30".into(), "20:15".into()]),
            timezone: Some("Europe/Paris".into()),
            target_language: Some("fr".into()),
            llm_enabled: Some(false),
            llm_provider: Some("backup".into()),
            retention_days: Some(7),
        })
        .unwrap();
    assert_eq!(updated.timezone, "Europe/Paris");
    assert_eq!(updated.target_language, "fr");
    assert!(!updated.llm_enabled);
    assert_eq!(updated.llm_provider, "backup");
    drop(news);

    let reopened = open(&directory, false);
    assert_eq!(reopened.settings().unwrap(), updated);
}

#[test]
fn version_two_database_upgrades_with_the_default_retention() {
    let directory = tempfile::tempdir().unwrap();
    drop(open(&directory, false));
    let connection = rusqlite::Connection::open(directory.path().join("news/news.sqlite")).unwrap();
    connection
        .execute_batch(
            "DROP TABLE deleted_articles;
             ALTER TABLE articles DROP COLUMN detail_status;
             ALTER TABLE articles DROP COLUMN detail_error;
             ALTER TABLE articles DROP COLUMN detail_attempts;
             ALTER TABLE articles DROP COLUMN ai_summary;
             ALTER TABLE articles DROP COLUMN ai_summary_lang;
             INSERT INTO articles (source_id, url_canon, title, discovered_at)
             VALUES (1, 'https://example.com/a', 'Long', 0), (1, 'https://example.com/b', 'Short', 0),
                    (1, 'https://example.com/c', 'Unread', 0);
             INSERT INTO article_details (article_id, markdown, fetched_at)
             SELECT id, CASE title WHEN 'Long' THEN printf('%.*c', 1500, 'x') ELSE 'x' END, 0
             FROM articles WHERE title != 'Unread';
             PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(connection);

    let news = open(&directory, false);
    assert_eq!(news.settings().unwrap().retention_days, 90);
    let mut statuses = news
        .articles(&ArticleQuery::default())
        .unwrap()
        .items
        .into_iter()
        .map(|article| (article.title, article.detail_status))
        .collect::<Vec<_>>();
    statuses.sort();
    assert_eq!(
        statuses,
        [
            ("Long", "ready"),
            ("Short", "partial"),
            ("Unread", "pending")
        ]
        .map(|(title, status)| (title.to_owned(), status.to_owned()))
    );
    news.update_settings(NewsSettingsPatch {
        retention_days: Some(1),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    assert_eq!(news.settings().unwrap().retention_days, 1);
}

#[test]
fn article_search_uses_only_current_language_translation() {
    let directory = tempfile::tempdir().unwrap();
    let news = open(&directory, false);
    let source_id = news.sources().list().unwrap()[0].id;
    news.update_settings(NewsSettingsPatch {
        target_language: Some("fr".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    news::test_support::insert_article(
        &news,
        news::test_support::ArticleSeed {
            source_id,
            url: "https://example.com/current".into(),
            title: "Original headline".into(),
            translated_title: Some("Titre traduit".into()),
            translated_language: Some("fr".into()),
            summary: "A summary".into(),
        },
    )
    .unwrap();
    news::test_support::insert_article(
        &news,
        news::test_support::ArticleSeed {
            source_id,
            url: "https://example.com/stale".into(),
            title: "Second headline".into(),
            translated_title: Some("Alte Überschrift".into()),
            translated_language: Some("de".into()),
            summary: "Another summary".into(),
        },
    )
    .unwrap();

    let current = news
        .articles(&ArticleQuery {
            q: Some("Titre traduit".into()),
            ..ArticleQuery::default()
        })
        .unwrap();
    assert_eq!(current.total, 1);
    assert_eq!(current.items[0].title, "Titre traduit");
    assert_eq!(current.items[0].original_title, "Original headline");

    let stale = news
        .articles(&ArticleQuery {
            q: Some("Alte Überschrift".into()),
            ..ArticleQuery::default()
        })
        .unwrap();
    assert_eq!(stale.total, 0);

    let original = news
        .articles(&ArticleQuery {
            q: Some("Second headline".into()),
            ..ArticleQuery::default()
        })
        .unwrap();
    assert_eq!(original.items[0].title, "Second headline");

    let source_topic = news
        .topics()
        .list()
        .unwrap()
        .into_iter()
        .find(|topic| topic.id == news.sources().list().unwrap()[0].topic_id)
        .unwrap();
    let filtered = news
        .articles(&ArticleQuery {
            topic: Some(source_topic.slug),
            source: Some(source_id),
            ..ArticleQuery::default()
        })
        .unwrap();
    assert_eq!(filtered.total, 2);
}

#[tokio::test]
async fn adding_a_private_host_is_rejected_unless_explicitly_allowed() {
    let directory = tempfile::tempdir().unwrap();
    let news = open(&directory, false);
    let topic_id = news.sources().list().unwrap()[0].topic_id;
    let result = news
        .sources()
        .add(NewSource {
            name: "Local feed".into(),
            rss_url: "http://127.0.0.1:8000/feed.xml".into(),
            topic_id,
            language: "en".into(),
            enabled: true,
            translate: "auto".into(),
            fetch_detail: true,
            content_selector: None,
        })
        .await;
    assert!(matches!(result, Err(news::NewsError::BlockedAddress)));

    let test_news = open(&directory, true);
    let allowed = test_news
        .sources()
        .add(NewSource {
            name: "Local test feed".into(),
            rss_url: "http://127.0.0.1:8000/feed.xml".into(),
            topic_id,
            language: "en".into(),
            enabled: true,
            translate: "auto".into(),
            fetch_detail: true,
            content_selector: None,
        })
        .await
        .unwrap();
    assert_eq!(allowed.name, "Local test feed");
}
