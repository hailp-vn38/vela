use std::{sync::Arc, time::Duration};

use news::{
    ArticleQuery, ArticleSummary, News, NewsConfig, NewsSettingsPatch, PageError, Ports,
    SourcePatch,
    test_support::{ArticleSeed, FakeClock, FakeLlm, FakePages, insert_article, open_with_clock},
};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

const NOW: i64 = 1_700_000_000;

/// All default sources are disabled except one whose language is `language`.
async fn open_news(
    directory: &TempDir,
    pages: &FakePages,
    llm: &FakeLlm,
    language: &str,
) -> (News, i64) {
    let news = open_with_clock(
        NewsConfig::new(directory.path().join("news.sqlite")).with_allow_private_hosts(true),
        Ports {
            pages: Arc::new(pages.clone()),
            llm: Some(Arc::new(llm.clone())),
        },
        Arc::new(FakeClock::new(NOW)),
    )
    .unwrap();
    let sources = news.sources().list().unwrap();
    for source in &sources {
        let patch = SourcePatch {
            enabled: Some(source.id == sources[0].id),
            language: Some(language.into()),
            fetch_detail: Some(true),
            ..SourcePatch::default()
        };
        news.sources().update(source.id, patch).await.unwrap();
    }
    (news, sources[0].id)
}

fn seed(news: &News, source_id: i64, url: &str) -> i64 {
    insert_article(
        news,
        ArticleSeed {
            source_id,
            url: url.into(),
            title: "Title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap()
}

fn listed(news: &News, id: i64) -> ArticleSummary {
    let page = news.articles(&ArticleQuery::default()).unwrap();
    page.items.into_iter().find(|item| item.id == id).unwrap()
}

/// Runs the schedule long enough for one prefetch pass over fakes, which never wait.
async fn run_pass(news: &News) {
    let cancellation = CancellationToken::new();
    let task = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    cancellation.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn articles_are_fetched_ahead_and_marked_by_outcome() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::default();
    let llm = FakeLlm::default();
    let (news, source_id) = open_news(&directory, &pages, &llm, "vi").await;
    let urls = ["1", "2", "3"].map(|name| format!("https://198.51.100.7/{name}"));
    pages.add_markdown(&urls[0], "x".repeat(1_500));
    pages.add_markdown(&urls[1], "short");
    pages.add_error(&urls[2], PageError::Status(403));
    let ids = urls.each_ref().map(|url| seed(&news, source_id, url));
    assert_eq!(listed(&news, ids[0]).detail_status, "pending");

    run_pass(&news).await;

    assert_eq!(listed(&news, ids[0]).detail_status, "ready");
    assert_eq!(listed(&news, ids[1]).detail_status, "partial");
    let failed = listed(&news, ids[2]);
    assert_eq!(failed.detail_status, "failed");
    assert_eq!(failed.detail_error.as_deref(), Some("http_403"));
    let source = news.sources().list().unwrap();
    let source = source.iter().find(|source| source.id == source_id).unwrap();
    assert_eq!((source.details_ready, source.details_attempted), (1, 3));

    let opened = pages.opened_urls().len();
    news.article(ids[0]).await.unwrap();
    assert_eq!(
        pages.opened_urls().len(),
        opened,
        "reading uses the stored page"
    );
    assert!(llm.calls().is_empty(), "same-language articles need no LLM");
}

#[tokio::test]
async fn failed_pages_are_tried_three_times() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::default();
    let (news, source_id) = open_news(&directory, &pages, &FakeLlm::default(), "vi").await;
    pages.add_error("https://198.51.100.7/a", PageError::Blocked);
    seed(&news, source_id, "https://198.51.100.7/a");

    for _ in 0..5 {
        run_pass(&news).await;
    }

    assert_eq!(pages.opened_urls().len(), 3);
}

#[tokio::test]
async fn unavailable_page_source_leaves_articles_pending() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::default();
    let (news, source_id) = open_news(&directory, &pages, &FakeLlm::default(), "vi").await;
    let ids = (0..10)
        .map(|index| {
            let url = format!("https://198.51.100.7/{index}");
            pages.add_error(&url, PageError::Unavailable("down".into()));
            seed(&news, source_id, &url)
        })
        .collect::<Vec<_>>();

    run_pass(&news).await;

    assert!(pages.opened_urls().len() <= 2, "the pass stops early");
    assert!(
        ids.iter()
            .all(|id| listed(&news, *id).detail_status == "pending")
    );
}

#[tokio::test]
async fn foreign_articles_get_a_summary_from_their_whole_text() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::default();
    let llm = FakeLlm::with_response("Tóm tắt đầy đủ\n[END]");
    let (news, source_id) = open_news(&directory, &pages, &llm, "en").await;
    let body = format!("{} last fact", "x".repeat(50_000));
    pages.add_markdown("https://198.51.100.7/long", body.clone());
    pages.add_markdown("https://198.51.100.7/short", "teaser");
    let long = seed(&news, source_id, "https://198.51.100.7/long");
    let short = seed(&news, source_id, "https://198.51.100.7/short");

    run_pass(&news).await;

    let calls = llm.calls();
    assert_eq!(calls.len(), 1, "partial articles are not summarized");
    assert!(calls[0].1.ends_with(&body), "the article is sent uncut");
    let detail = news.article_without_translating(long).await.unwrap();
    assert_eq!(detail.ai_summary.as_deref(), Some("Tóm tắt đầy đủ"));
    assert_eq!(detail.markdown, body);
    let partial = news.article_without_translating(short).await.unwrap();
    assert_eq!(partial.ai_summary, None);

    news.update_settings(NewsSettingsPatch {
        target_language: Some("fr".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let detail = news.article_without_translating(long).await.unwrap();
    assert_eq!(
        detail.ai_summary, None,
        "a summary in another language is not shown"
    );
}

#[tokio::test]
async fn cut_off_summary_is_not_stored() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::with_markdown("https://198.51.100.7/a", "x".repeat(1_500));
    let llm = FakeLlm::with_response("Tóm tắt bị cắt giữa");
    let (news, source_id) = open_news(&directory, &pages, &llm, "en").await;
    let id = seed(&news, source_id, "https://198.51.100.7/a");

    run_pass(&news).await;

    let detail = news.article_without_translating(id).await.unwrap();
    assert_eq!(detail.ai_summary, None);
}

#[tokio::test]
async fn original_is_returned_without_waiting_for_the_translation() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::with_markdown("https://198.51.100.7/a", "Original");
    let llm = FakeLlm::with_response("Bản dịch");
    let (news, source_id) = open_news(&directory, &pages, &llm, "en").await;
    let id = seed(&news, source_id, "https://198.51.100.7/a");

    let original = news.article_without_translating(id).await.unwrap();
    assert_eq!(original.markdown, "Original");
    assert!(original.translation_pending);
    assert!(llm.calls().is_empty());

    assert_eq!(news.article(id).await.unwrap().markdown, "Bản dịch");
    let translated = news.article_without_translating(id).await.unwrap();
    assert_eq!(translated.markdown, "Bản dịch");
    assert!(!translated.translation_pending);
}
