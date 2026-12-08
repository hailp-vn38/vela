use std::{sync::Arc, time::Duration};

use news::{
    LlmError, News, NewsConfig, NewsError, NewsSettingsPatch, PageError, Ports, SourcePatch,
    test_support::{ArticleSeed, FakeClock, FakeLlm, FakePages, insert_article, open_with_clock},
};
use tempfile::TempDir;

fn open_news(directory: &TempDir, pages: FakePages) -> News {
    open_news_with_clock(directory, pages, Arc::new(FakeClock::new(1_700_000_000)))
}

fn open_news_with_clock(directory: &TempDir, pages: FakePages, clock: Arc<FakeClock>) -> News {
    open_with_clock(
        NewsConfig::new(directory.path().join("news.sqlite")).with_allow_private_hosts(true),
        Ports {
            pages: Arc::new(pages),
            llm: None,
        },
        clock,
    )
    .unwrap()
}

fn open_news_with_llm(
    directory: &TempDir,
    pages: FakePages,
    clock: Arc<FakeClock>,
    llm: FakeLlm,
) -> News {
    open_with_clock(
        NewsConfig::new(directory.path().join("news.sqlite")).with_allow_private_hosts(true),
        Ports {
            pages: Arc::new(pages),
            llm: Some(Arc::new(llm)),
        },
        clock,
    )
    .unwrap()
}

#[tokio::test]
async fn article_lookup_for_missing_id_returns_not_found() {
    let directory = tempfile::tempdir().unwrap();
    let news = open_news(&directory, FakePages::default());

    assert!(matches!(
        news.article(42).await,
        Err(NewsError::NotFound(_))
    ));
}

#[tokio::test]
async fn article_fetches_markdown_for_sources_with_detail_enabled() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.7/article";
    let pages = FakePages::with_markdown(url, "# Article body");
    let news = open_news(&directory, pages.clone());
    let source_id = news.sources().list().unwrap()[0].id;
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id,
            url: url.into(),
            title: "Original title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.article.url, url);
    assert_eq!(detail.markdown, "# Article body");
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test]
async fn article_uses_summary_without_opening_page_when_detail_fetch_is_disabled() {
    let directory = tempfile::tempdir().unwrap();
    let pages = FakePages::default();
    let news = open_news(&directory, pages.clone());
    let source = news.sources().list().unwrap()[0].clone();
    news.sources()
        .update(
            source.id,
            SourcePatch {
                fetch_detail: Some(false),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: "https://198.51.100.8/document".into(),
            title: "Document notice".into(),
            translated_title: None,
            translated_language: None,
            summary: "Read the original PDF notice.".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, "Read the original PDF notice.");
    assert_eq!(detail.article.url, "https://198.51.100.8/document");
    assert!(pages.opened_urls().is_empty());
}

#[tokio::test]
async fn article_reuses_cached_markdown_until_seven_days_have_elapsed() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.9/article";
    let pages = FakePages::with_markdown(url, "# Cached article");
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_clock(&directory, pages.clone(), Arc::clone(&clock));
    let source_id = news.sources().list().unwrap()[0].id;
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id,
            url: url.into(),
            title: "Cached title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Cached summary".into(),
        },
    )
    .unwrap();

    let first = news.article(id).await.unwrap();
    let second = news.article(id).await.unwrap();
    assert_eq!(first.markdown, "# Cached article");
    assert_eq!(second.markdown, "# Cached article");
    assert_eq!(pages.opened_urls().len(), 1);

    clock.advance(7 * 24 * 60 * 60 + 1);
    let after_expiry = news.article(id).await.unwrap();

    assert_eq!(after_expiry.markdown, "# Cached article");
    assert_eq!(pages.opened_urls().len(), 2);
}

#[tokio::test]
async fn page_error_returns_rss_summary_and_is_not_cached() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.10/article";
    let pages = FakePages::default();
    pages.add_error(url, PageError::Status(403));
    let news = open_news(&directory, pages.clone());
    let source_id = news.sources().list().unwrap()[0].id;
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id,
            url: url.into(),
            title: "Blocked title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary remains available.".into(),
        },
    )
    .unwrap();

    let first = news.article(id).await.unwrap();
    let second = news.article(id).await.unwrap();

    assert_eq!(first.markdown, "RSS summary remains available.");
    assert_eq!(second.markdown, "RSS summary remains available.");
    assert_eq!(first.article.url, url);
    assert_eq!(pages.opened_urls(), vec![url, url]);
}

#[tokio::test]
async fn article_uses_first_custom_selector_result_at_least_1500_characters() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.11/article";
    let pages = FakePages::with_markdown(url, "whole document");
    let custom = "c".repeat(1_500);
    pages.add_selector_markdown(url, ".custom-body", custom.clone());
    pages.add_selector_markdown(url, "article", "a".repeat(2_000));
    pages.add_selector_markdown(url, "main", "m".repeat(2_500));
    let news = open_news(&directory, pages.clone());
    let source = news.sources().list().unwrap()[0].clone();
    news.sources()
        .update(
            source.id,
            SourcePatch {
                content_selector: Some(Some(".custom-body".into())),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Selector title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Selector summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, custom);
    assert_eq!(
        pages
            .markdown_requests()
            .iter()
            .map(|request| request.selector.as_deref())
            .collect::<Vec<_>>(),
        vec![Some(".custom-body")]
    );
}

#[tokio::test]
async fn article_uses_longest_matched_selector_when_none_reaches_1500_characters() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.12/article";
    let pages = FakePages::with_markdown(url, "whole document");
    pages.add_selector_markdown(url, ".custom-body", "custom");
    pages.add_selector_markdown(url, "article", "longest matched article");
    pages.add_selector_markdown(url, "main", "short");
    let news = open_news(&directory, pages.clone());
    let source = news.sources().list().unwrap()[0].clone();
    news.sources()
        .update(
            source.id,
            SourcePatch {
                content_selector: Some(Some(".custom-body".into())),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Selector title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Selector summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, "longest matched article");
    assert_eq!(
        pages
            .markdown_requests()
            .iter()
            .map(|request| request.selector.as_deref())
            .collect::<Vec<_>>(),
        vec![Some(".custom-body"), Some("article"), Some("main")]
    );
}

#[tokio::test]
async fn article_uses_whole_page_only_when_no_selector_matches() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.13/article";
    let pages = FakePages::with_markdown(url, "whole document fallback");
    pages.add_selector_miss(url, ".custom-body");
    pages.add_selector_miss(url, "article");
    pages.add_selector_miss(url, "main");
    let news = open_news(&directory, pages.clone());
    let source = news.sources().list().unwrap()[0].clone();
    news.sources()
        .update(
            source.id,
            SourcePatch {
                content_selector: Some(Some(".custom-body".into())),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Selector title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Selector summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, "whole document fallback");
    assert_eq!(
        pages
            .markdown_requests()
            .iter()
            .map(|request| request.selector.as_deref())
            .collect::<Vec<_>>(),
        vec![Some(".custom-body"), Some("article"), Some("main"), None]
    );
}

#[tokio::test]
async fn concurrent_article_reads_open_page_once() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.14/article";
    let pages = FakePages::with_markdown(url, "# Shared article");
    let news = open_news(&directory, pages.clone());
    let source_id = news.sources().list().unwrap()[0].id;
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id,
            url: url.into(),
            title: "Shared title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Shared summary".into(),
        },
    )
    .unwrap();

    let (first, second) = tokio::join!(news.article(id), news.article(id));

    assert_eq!(first.unwrap().markdown, "# Shared article");
    assert_eq!(second.unwrap().markdown, "# Shared article");
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test]
async fn article_translates_markdown_to_the_configured_language() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.15/article";
    let pages = FakePages::with_markdown(url, "# Original article");
    let llm = FakeLlm::with_response("# Bài viết đã dịch");
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages.clone(), clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Original title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, "# Bài viết đã dịch");
    assert_eq!(detail.markdown_translated_lang.as_deref(), Some("vi"));
    assert_eq!(llm.calls().len(), 1);
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test]
async fn article_does_not_translate_markdown_over_40000_characters() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.16/article";
    let markdown = "x".repeat(40_001);
    let pages = FakePages::with_markdown(url, markdown.clone());
    let llm = FakeLlm::with_response("should not be used");
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages.clone(), clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Long title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Long summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, markdown);
    assert!(llm.calls().is_empty());
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test]
async fn article_translates_long_markdown_in_multiple_chunks() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.17/article";
    let markdown = "x".repeat(6_001);
    let pages = FakePages::with_markdown(url, markdown);
    let llm = FakeLlm::with_response("translated chunk");
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages, clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Chunked title".into(),
            translated_title: None,
            translated_language: None,
            summary: "Chunked summary".into(),
        },
    )
    .unwrap();

    let detail = news.article(id).await.unwrap();

    assert_eq!(detail.markdown, "translated chunktranslated chunk");
    assert_eq!(detail.markdown_translated_lang.as_deref(), Some("vi"));
    assert_eq!(llm.calls().len(), 2);
    assert!(
        llm.calls()
            .iter()
            .all(|(_, user)| user.contains("target_language: vi"))
    );
}

#[tokio::test]
async fn article_retranslates_cached_markdown_after_target_language_changes() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.18/article";
    let pages = FakePages::with_markdown(url, "# Original article");
    let llm = FakeLlm::with_response("# Vietnamese article");
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages.clone(), clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Original title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap();

    assert_eq!(
        news.article(id).await.unwrap().markdown,
        "# Vietnamese article"
    );
    llm.set_response("# French article");
    news.update_settings(NewsSettingsPatch {
        target_language: Some("fr".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();

    let translated = news.article(id).await.unwrap();

    assert_eq!(translated.markdown, "# French article");
    assert_eq!(translated.markdown_translated_lang.as_deref(), Some("fr"));
    assert_eq!(llm.calls().len(), 2);
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test(start_paused = true)]
async fn article_translation_timeout_returns_original_and_can_retry() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.19/article";
    let pages = FakePages::with_markdown(url, "# Original article");
    let llm = FakeLlm::with_response("# Slow translation");
    llm.set_delay(Duration::from_secs(61));
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages.clone(), clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Original title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap();

    let news_for_task = news.clone();
    let task = tokio::spawn(async move { news_for_task.article(id).await });
    while llm.calls().is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(60)).await;
    let timed_out = task.await.unwrap().unwrap();

    assert_eq!(timed_out.markdown, "# Original article");
    assert_eq!(timed_out.markdown_translated_lang, None);
    assert_eq!(llm.calls().len(), 1);

    llm.set_delay(Duration::ZERO);
    llm.set_response("# Quick translation");
    let retried = news.article(id).await.unwrap();

    assert_eq!(retried.markdown, "# Quick translation");
    assert_eq!(llm.calls().len(), 2);
    assert_eq!(pages.opened_urls(), vec![url]);
}

#[tokio::test]
async fn article_translation_failure_returns_original_and_retries_from_cache() {
    let directory = tempfile::tempdir().unwrap();
    let url = "https://198.51.100.20/article";
    let pages = FakePages::with_markdown(url, "# Original article");
    let llm = FakeLlm::with_response("unused");
    llm.set_error(LlmError("provider unavailable".into()));
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news_with_llm(&directory, pages.clone(), clock, llm.clone());
    news.update_settings(NewsSettingsPatch {
        target_language: Some("vi".into()),
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let source = news
        .sources()
        .list()
        .unwrap()
        .into_iter()
        .find(|source| source.language == "en" && source.translate == "auto")
        .unwrap();
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: url.into(),
            title: "Original title".into(),
            translated_title: None,
            translated_language: None,
            summary: "RSS summary".into(),
        },
    )
    .unwrap();

    let failed = news.article(id).await.unwrap();
    assert_eq!(failed.markdown, "# Original article");
    assert_eq!(failed.markdown_translated_lang, None);

    llm.set_response("# Recovered translation");
    let retried = news.article(id).await.unwrap();

    assert_eq!(retried.markdown, "# Recovered translation");
    assert_eq!(retried.markdown_translated_lang.as_deref(), Some("vi"));
    assert_eq!(llm.calls().len(), 2);
    assert_eq!(pages.opened_urls(), vec![url]);
}
