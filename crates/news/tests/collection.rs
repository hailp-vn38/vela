use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Redirect,
    routing::get,
};
use news::{
    ArticleQuery, NewSource, News, NewsConfig, NewsSettingsPatch, Ports, SourcePatch,
    test_support::{
        ArticleSeed, FakeClock, FakeLlm, FakePages, insert_article_at, insert_running_run,
        next_scheduled_run, open_with_clock,
    },
};
use tokio::{
    net::TcpListener,
    sync::{Notify, Semaphore},
    task::JoinHandle,
    time::sleep,
};
use tokio_util::sync::CancellationToken;

const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Feed</title><item>
  <title>   </title>
  <link>https://example.com/story?utm_source=feed&amp;keep=1#latest</link>
  <description>A headline from the RSS description.</description>
  <pubDate>Tue, 14 Nov 2023 22:13:20 GMT</pubDate>
  <media:thumbnail url="/images/cover.jpg"/>
</item></channel></rss>"#;

async fn serve_feed(body: String) -> (String, JoinHandle<()>) {
    let app = Router::new()
        .route("/feed.xml", get(feed))
        .route("/redirect", get(redirect))
        .with_state(Arc::new(body));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}/feed.xml"), task)
}

async fn serve_failed_feed() -> (String, JoinHandle<()>) {
    let app = Router::new().route("/feed.xml", get(|| async { StatusCode::BAD_GATEWAY }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}/feed.xml"), task)
}

async fn redirect() -> Redirect {
    Redirect::temporary("/feed.xml")
}

async fn feed(State(body): State<Arc<String>>) -> (HeaderMap, String) {
    (
        HeaderMap::from_iter([(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/rss+xml"),
        )]),
        body.as_ref().clone(),
    )
}

async fn wait_for_done(news: &News) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if news
                .latest_run()
                .unwrap()
                .is_some_and(|run| run.status == "done")
            {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("manual refresh should finish");
}

async fn wait_for_new_run(news: &News, previous_id: i64) -> news::RunSummary {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(run) = news.latest_run().unwrap()
                && run.id > previous_id
                && run.status == "done"
            {
                return run;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("next manual refresh should finish")
}

fn open_news(
    directory: &tempfile::TempDir,
    clock: Arc<FakeClock>,
    allow_private_hosts: bool,
    llm: Option<Arc<dyn news::Llm>>,
) -> News {
    open_with_clock(
        NewsConfig::new(directory.path().join("news.sqlite"))
            .with_allow_private_hosts(allow_private_hosts),
        Ports {
            pages: Arc::new(FakePages::default()),
            llm,
        },
        clock,
    )
    .unwrap()
}

async fn disable_default_sources(news: &News) {
    for source in news.sources().list().unwrap() {
        news.sources()
            .update(
                source.id,
                SourcePatch {
                    enabled: Some(false),
                    ..SourcePatch::default()
                },
            )
            .await
            .unwrap();
    }
}

async fn add_feed_source(news: &News, name: &str, url: String, translate: &str) -> i64 {
    news.sources()
        .add(NewSource {
            name: name.into(),
            rss_url: url,
            topic_id: news.sources().list().unwrap()[0].topic_id,
            language: "en".into(),
            enabled: true,
            translate: translate.into(),
            fetch_detail: true,
            content_selector: None,
        })
        .await
        .unwrap()
        .id
}

fn configure_manual_schedule(news: &News) {
    news.update_settings(NewsSettingsPatch {
        refresh_times: Some(vec!["23:59".into()]),
        timezone: Some("UTC".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
}

#[derive(Clone)]
struct DelayedFeed {
    body: Arc<String>,
    started: Arc<Notify>,
    release: Arc<Semaphore>,
    requests: Arc<AtomicUsize>,
}

async fn delayed_feed(State(feed): State<Arc<DelayedFeed>>) -> (HeaderMap, String) {
    feed.requests.fetch_add(1, Ordering::SeqCst);
    feed.started.notify_one();
    feed.release.acquire().await.unwrap().forget();
    (
        HeaderMap::from_iter([(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/rss+xml"),
        )]),
        feed.body.as_ref().clone(),
    )
}

async fn serve_delayed_feed(body: String) -> (String, Arc<DelayedFeed>, JoinHandle<()>) {
    let feed = Arc::new(DelayedFeed {
        body: Arc::new(body),
        started: Arc::new(Notify::new()),
        release: Arc::new(Semaphore::new(0)),
        requests: Arc::new(AtomicUsize::new(0)),
    });
    let app = Router::new()
        .route("/feed.xml", get(delayed_feed))
        .with_state(Arc::clone(&feed));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}/feed.xml"), feed, task)
}

#[tokio::test]
async fn manual_refresh_collects_rss_and_uses_description_for_empty_titles() {
    let directory = tempfile::tempdir().unwrap();
    let (feed_url, server) = serve_feed(RSS.to_owned()).await;
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_with_clock(
        NewsConfig::new(directory.path().join("news.sqlite")).with_allow_private_hosts(true),
        Ports {
            pages: Arc::new(FakePages::default()),
            llm: None,
        },
        clock,
    )
    .unwrap();

    for source in news.sources().list().unwrap() {
        news.sources()
            .update(
                source.id,
                SourcePatch {
                    enabled: Some(false),
                    ..SourcePatch::default()
                },
            )
            .await
            .unwrap();
    }
    let topic_id = news.sources().list().unwrap()[0].topic_id;
    news.sources()
        .add(NewSource {
            name: "Local feed".into(),
            rss_url: feed_url,
            topic_id,
            language: "en".into(),
            enabled: true,
            translate: "off".into(),
            fetch_detail: true,
            content_selector: None,
        })
        .await
        .unwrap();
    news.update_settings(NewsSettingsPatch {
        refresh_times: Some(vec!["23:59".into()]),
        timezone: Some("UTC".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();

    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    news.refresh();
    wait_for_done(&news).await;

    let page = news.articles(&Default::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].title, "A headline from the RSS description.");
    assert_eq!(page.items[0].url, "https://example.com/story?keep=1");
    assert_eq!(
        page.items[0].summary,
        "A headline from the RSS description."
    );
    assert!(
        page.items[0]
            .image_url
            .as_deref()
            .is_some_and(|url| url.ends_with("/images/cover.jpg"))
    );

    cancellation.cancel();
    scheduler.await.unwrap();
    server.abort();
}

#[tokio::test]
async fn refreshes_coalesce_while_the_current_feed_request_is_running() {
    let directory = tempfile::tempdir().unwrap();
    let (feed_url, feed, server) = serve_delayed_feed(RSS.to_owned()).await;
    let news = open_news(
        &directory,
        Arc::new(FakeClock::new(1_700_000_000)),
        true,
        None,
    );
    disable_default_sources(&news).await;
    add_feed_source(&news, "Local feed", feed_url, "off").await;
    configure_manual_schedule(&news);

    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    news.refresh();
    tokio::time::timeout(Duration::from_secs(2), feed.started.notified())
        .await
        .expect("first feed request should start");
    news.refresh();
    news.refresh();
    feed.release.add_permits(1);
    wait_for_done(&news).await;
    sleep(Duration::from_millis(50)).await;

    assert_eq!(feed.requests.load(Ordering::SeqCst), 1);
    assert_eq!(news.latest_run().unwrap().unwrap().id, 1);
    cancellation.cancel();
    scheduler.await.unwrap();
    server.abort();
}

#[tokio::test]
async fn failed_sources_do_not_stop_later_sources_and_private_feeds_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let (failed_url, failed_server) = serve_failed_feed().await;
    let (good_url, good_server) = serve_feed(RSS.to_owned()).await;
    let news = open_news(
        &directory,
        Arc::new(FakeClock::new(1_700_000_000)),
        true,
        None,
    );
    disable_default_sources(&news).await;
    add_feed_source(&news, "A failed feed", failed_url, "off").await;
    add_feed_source(&news, "B working feed", good_url, "off").await;
    configure_manual_schedule(&news);

    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    news.refresh();
    wait_for_done(&news).await;

    let run = news.latest_run().unwrap().unwrap();
    assert_eq!(run.stats.sources_failed, 1);
    assert_eq!(run.stats.sources_succeeded, 1);
    assert_eq!(news.articles(&ArticleQuery::default()).unwrap().total, 1);
    cancellation.cancel();
    scheduler.await.unwrap();
    failed_server.abort();
    good_server.abort();

    let restricted = open_news(
        &directory,
        Arc::new(FakeClock::new(1_700_000_000)),
        false,
        None,
    );
    let result = restricted
        .sources()
        .test_feed("http://127.0.0.1:1/feed.xml")
        .await;
    assert!(matches!(result, Err(news::NewsError::BlockedAddress)));
}

#[tokio::test]
async fn test_feed_follows_checked_redirects() {
    let directory = tempfile::tempdir().unwrap();
    let (feed_url, server) = serve_feed(RSS.to_owned()).await;
    let redirect_url = feed_url.replace("/feed.xml", "/redirect");
    let news = open_news(
        &directory,
        Arc::new(FakeClock::new(1_700_000_000)),
        true,
        None,
    );

    let items = news.sources().test_feed(&redirect_url).await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].url, "https://example.com/story?keep=1");
    server.abort();
}

#[tokio::test]
async fn collection_obeys_translation_policy_and_retranslates_for_new_language() {
    let directory = tempfile::tempdir().unwrap();
    let (feed_url, server) = serve_feed(RSS.to_owned()).await;
    let llm = FakeLlm::with_response(r#"{"translations":["Tiêu đề tiếng Việt"]}"#);
    let news = open_news(
        &directory,
        Arc::new(FakeClock::new(1_700_000_000)),
        true,
        Some(Arc::new(llm.clone())),
    );
    disable_default_sources(&news).await;
    let source_id = add_feed_source(&news, "Local feed", feed_url, "off").await;
    configure_manual_schedule(&news);

    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    news.refresh();
    wait_for_done(&news).await;
    let page = news.articles(&ArticleQuery::default()).unwrap();
    assert_eq!(page.items[0].title, "A headline from the RSS description.");
    assert!(llm.calls().is_empty());

    news.sources()
        .update(
            source_id,
            SourcePatch {
                translate: Some("auto".into()),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap();
    let settings = news
        .update_settings(NewsSettingsPatch {
            llm_enabled: Some(true),
            llm_provider: Some(" backup ".into()),
            ..NewsSettingsPatch::default()
        })
        .unwrap();
    assert_eq!(settings.llm_provider, "backup");
    let previous = news.latest_run().unwrap().unwrap().id;
    news.refresh();
    wait_for_new_run(&news, previous).await;
    assert_eq!(llm.calls().len(), 1);
    assert_eq!(llm.providers(), ["backup"]);
    assert_eq!(
        news.articles(&ArticleQuery::default()).unwrap().items[0].title,
        "Tiêu đề tiếng Việt"
    );

    llm.set_response(r#"{"translations":["Titre en français"]}"#);
    news.update_settings(NewsSettingsPatch {
        target_language: Some("fr".into()),
        llm_enabled: Some(false),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let previous = news.latest_run().unwrap().unwrap().id;
    news.refresh();
    wait_for_new_run(&news, previous).await;
    assert_eq!(llm.calls().len(), 1);
    assert_eq!(
        news.articles(&ArticleQuery::default()).unwrap().items[0].title,
        "A headline from the RSS description."
    );

    news.update_settings(NewsSettingsPatch {
        llm_enabled: Some(true),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let previous = news.latest_run().unwrap().unwrap().id;
    news.refresh();
    wait_for_new_run(&news, previous).await;
    assert_eq!(llm.calls().len(), 2);
    assert_eq!(llm.providers(), ["backup", "backup"]);
    assert_eq!(
        news.articles(&ArticleQuery::default()).unwrap().items[0].title,
        "Titre en français"
    );

    cancellation.cancel();
    scheduler.await.unwrap();
    server.abort();
}

#[test]
fn next_schedule_uses_configured_iana_timezone_and_fake_clock() {
    let directory = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(1_700_000_000));
    let news = open_news(&directory, Arc::clone(&clock), true, None);
    news.update_settings(NewsSettingsPatch {
        refresh_times: Some(vec!["07:00".into()]),
        timezone: Some("Asia/Ho_Chi_Minh".into()),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    assert_eq!(
        next_scheduled_run(&news).unwrap(),
        "2023-11-15T00:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second()
    );

    clock.set(1_700_000_000);
    news.update_settings(NewsSettingsPatch {
        refresh_times: Some(vec!["06:00".into()]),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    assert_eq!(
        next_scheduled_run(&news).unwrap(),
        "2023-11-14T23:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second()
    );
}

#[tokio::test]
async fn startup_aborts_interrupted_runs_and_collection_prunes_old_articles() {
    let directory = tempfile::tempdir().unwrap();
    let now = 1_700_000_000;
    let clock = Arc::new(FakeClock::new(now));
    let news = open_news(&directory, Arc::clone(&clock), true, None);
    disable_default_sources(&news).await;
    let source_id = news.sources().list().unwrap()[0].id;
    insert_article_at(
        &news,
        ArticleSeed {
            source_id,
            url: "https://example.com/old".into(),
            title: "Old article".into(),
            translated_title: None,
            translated_language: None,
            summary: "Old summary".into(),
        },
        now - 91 * 24 * 60 * 60,
    )
    .unwrap();
    insert_article_at(
        &news,
        ArticleSeed {
            source_id,
            url: "https://example.com/current".into(),
            title: "Current article".into(),
            translated_title: None,
            translated_language: None,
            summary: "Current summary".into(),
        },
        now,
    )
    .unwrap();
    insert_running_run(&news, "manual").unwrap();
    drop(news);

    let reopened = open_news(&directory, clock, true, None);
    assert_eq!(reopened.latest_run().unwrap().unwrap().status, "aborted");
    configure_manual_schedule(&reopened);
    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(reopened.clone().run_schedule(cancellation.clone()));
    reopened.refresh();
    wait_for_done(&reopened).await;

    let page = reopened.articles(&ArticleQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].title, "Current article");
    cancellation.cancel();
    scheduler.await.unwrap();
}

#[tokio::test]
async fn retention_setting_deletes_older_articles_and_the_feed_does_not_restore_them() {
    let directory = tempfile::tempdir().unwrap();
    let now = 1_700_000_000;
    let day = 24 * 60 * 60;
    let clock = Arc::new(FakeClock::new(now));
    let news = open_news(&directory, Arc::clone(&clock), true, None);
    disable_default_sources(&news).await;
    let (url, server) = serve_feed(RSS.into()).await;
    let source_id = add_feed_source(&news, "Feed", url, "off").await;
    configure_manual_schedule(&news);
    let cancellation = CancellationToken::new();
    let scheduler = tokio::spawn(news.clone().run_schedule(cancellation.clone()));
    news.refresh();
    wait_for_done(&news).await;
    assert_eq!(news.settings().unwrap().retention_days, 90);

    clock.advance(3 * day);
    insert_article_at(
        &news,
        ArticleSeed {
            source_id,
            url: "https://example.com/recent".into(),
            title: "Recent article".into(),
            translated_title: None,
            translated_language: None,
            summary: String::new(),
        },
        now + 2 * day,
    )
    .unwrap();
    let set_retention = |days| {
        news.update_settings(NewsSettingsPatch {
            retention_days: Some(days),
            ..NewsSettingsPatch::default()
        })
    };
    for invalid in [0, 8, 30] {
        assert!(set_retention(invalid).is_err());
    }
    assert_eq!(set_retention(7).unwrap().retention_days, 7);
    assert_eq!(news.articles(&ArticleQuery::default()).unwrap().total, 2);
    set_retention(2).unwrap();
    let page = news.articles(&ArticleQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].title, "Recent article");

    let previous = news.latest_run().unwrap().unwrap().id;
    news.refresh();
    let run = wait_for_new_run(&news, previous).await;
    assert_eq!(run.stats.articles_found, 1);
    assert_eq!(run.stats.articles_added, 0);

    // Collection keeps applying the setting as articles age.
    clock.advance(2 * day);
    news.refresh();
    wait_for_new_run(&news, run.id).await;
    assert_eq!(news.articles(&ArticleQuery::default()).unwrap().total, 0);
    cancellation.cancel();
    scheduler.await.unwrap();
    server.abort();
}
