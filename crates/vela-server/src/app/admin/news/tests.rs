use super::*;
use crate::{
    app::{admin_web_token, router_with_state, start_background},
    config::AppConfig,
    database::Database,
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
};
use ::news::{
    NewSource, News, NewsConfig, NewsSettingsPatch, Ports, SourcePatch, TopicPatch,
    test_support::{ArticleSeed, FakeLlm, FakePages, insert_article},
};
use axum::{Router, routing::get};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn admin_news_routes_cover_auth_articles_refresh_and_settings_crud() {
    let temp_dir = std::env::temp_dir().join(format!("news-admin-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mut config: AppConfig = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[api]
enabled = true
jwt_secret = "news-test-jwt-signing-secret-0123456789"
"#,
    )
    .unwrap();
    config.database.url = format!("sqlite://{}?mode=rwc", temp_dir.join("vela.db").display());
    let database = Database::connect(&config.database).await.unwrap();
    admin_web_token::seed_default_admin_password(database.pool()).await;

    let pages = FakePages::with_markdown(
        "https://example.com/rust-story",
        "# Rust News\n\nA story about Rust.\n",
    );
    let llm = FakeLlm::with_response("{}");
    let news = News::open(
        NewsConfig::new(temp_dir.join("news.sqlite")).with_allow_private_hosts(true),
        Ports {
            pages: Arc::new(pages.clone()),
            llm: Some(Arc::new(llm)),
        },
    )
    .unwrap();
    news.update_settings(NewsSettingsPatch {
        target_language: Some("en".into()),
        llm_enabled: Some(false),
        ..NewsSettingsPatch::default()
    })
    .unwrap();
    let sources = news.sources().list().unwrap();
    let technology = news
        .topics()
        .list()
        .unwrap()
        .into_iter()
        .find(|topic| topic.slug == "technology")
        .unwrap();
    let source_id = sources
        .iter()
        .find(|source| source.topic_id == technology.id)
        .unwrap()
        .id;
    for source in sources {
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
    let article_id = insert_article(
        &news,
        ArticleSeed {
            source_id,
            url: "https://example.com/rust-story".into(),
            title: "Rust News headline".into(),
            translated_title: None,
            translated_language: None,
            summary: "A short story about Rust.".into(),
        },
    )
    .unwrap();

    let feed_release = Arc::new(tokio::sync::Notify::new());
    let feed_release_for_server = Arc::clone(&feed_release);
    let feed_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let feed_url = format!("http://{}/feed.xml", feed_listener.local_addr().unwrap());
    let slow_feed_url = format!("http://{}/slow.xml", feed_listener.local_addr().unwrap());
    let feed_server = tokio::spawn(async move {
        const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Test</title><item><title>Feed story</title><link>https://example.com/feed-story</link><description>Feed description</description></item></channel></rss>"#;
        let slow_feed_release = Arc::clone(&feed_release_for_server);
        axum::serve(
            feed_listener,
            Router::new()
                .route(
                    "/feed.xml",
                    get(|| async {
                        (
                            [(axum::http::header::CONTENT_TYPE, "application/rss+xml")],
                            RSS,
                        )
                    }),
                )
                .route(
                    "/slow.xml",
                    get(move || {
                        let feed_release = Arc::clone(&slow_feed_release);
                        async move {
                            feed_release.notified().await;
                            (
                                [(axum::http::header::CONTENT_TYPE, "application/rss+xml")],
                                RSS,
                            )
                        }
                    }),
                ),
        )
        .await
        .unwrap();
    });

    let lifecycle = RuntimeLifecycle::from_config(&config);
    let mut state = AppState::from_provider_set_with_database_and_shutdown(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        Arc::clone(&lifecycle),
    );
    state.news = Some(news.clone());
    start_background(&state);
    start_background(&state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, router_with_state(state))
            .await
            .unwrap();
    });
    let client = reqwest::Client::new();

    let unauthenticated = client
        .get(format!("{base}/api/admin/news/articles"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

    let token = admin_web_token::admin_web_token(&client, &base).await;
    let list: Value = client
        .get(format!(
            "{base}/api/admin/news/articles?topic=technology&q=Rust"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], article_id);

    let detail: Value = client
        .get(format!("{base}/api/admin/news/articles/{article_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["markdown"], "# Rust News\n\nA story about Rust.\n");
    assert_eq!(pages.opened_urls(), ["https://example.com/rust-story"]);
    assert_eq!(detail["detail_status"], "partial");
    let original: Value = client
        .get(format!(
            "{base}/api/admin/news/articles/{article_id}?translate=false"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(original["translation_pending"], false);
    let missing = client
        .get(format!("{base}/api/admin/news/articles/999999"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let tested_feed: Value = client
        .post(format!("{base}/api/admin/news/sources/test"))
        .bearer_auth(&token)
        .json(&json!({"rss_url": feed_url}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(tested_feed[0]["title"], "Feed story");

    let created_source: Value = client
        .post(format!("{base}/api/admin/news/sources"))
        .bearer_auth(&token)
        .json(&NewSource {
            name: "Admin test source".into(),
            rss_url: slow_feed_url,
            topic_id: technology.id,
            language: "en".into(),
            enabled: true,
            translate: "auto".into(),
            fetch_detail: true,
            content_selector: None,
        })
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let created_source_id = created_source["id"].as_i64().unwrap();
    let source_list: Value = client
        .get(format!("{base}/api/admin/news/sources"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        source_list
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["id"] == created_source_id)
    );
    let updated_source: Value = client
        .put(format!("{base}/api/admin/news/sources/{created_source_id}"))
        .bearer_auth(&token)
        .json(&json!({"name":"Renamed source","content_selector":"article"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated_source["name"], "Renamed source");
    assert_eq!(updated_source["content_selector"], "article");
    let created_topic: Value = client
        .post(format!("{base}/api/admin/news/topics"))
        .bearer_auth(&token)
        .json(&json!({"slug":"admin_test","name":"Admin test"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let created_topic_id = created_topic["id"].as_i64().unwrap();
    let topic_list: Value = client
        .get(format!("{base}/api/admin/news/topics"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        topic_list
            .as_array()
            .unwrap()
            .iter()
            .any(|topic| topic["id"] == created_topic_id)
    );
    let updated_topic: Value = client
        .put(format!("{base}/api/admin/news/topics/{created_topic_id}"))
        .bearer_auth(&token)
        .json(&TopicPatch {
            name: Some("Updated topic".into()),
            ..TopicPatch::default()
        })
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated_topic["name"], "Updated topic");
    assert_eq!(
        client
            .delete(format!("{base}/api/admin/news/topics/{created_topic_id}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    let settings: Value = client
        .get(format!("{base}/api/admin/news/settings"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(settings["target_language"], "en");
    let updated_settings: Value = client
        .put(format!("{base}/api/admin/news/settings"))
        .bearer_auth(&token)
        .json(&NewsSettingsPatch {
            refresh_times: Some(vec!["06:30".into()]),
            timezone: Some("UTC".into()),
            target_language: Some("vi".into()),
            llm_enabled: Some(false),
            llm_provider: None,
            retention_days: Some(3),
        })
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated_settings["timezone"], "UTC");
    assert_eq!(updated_settings["target_language"], "vi");
    assert_eq!(updated_settings["llm_provider"], "");
    assert_eq!(updated_settings["retention_days"], 3);

    let providers: Value = client
        .get(format!("{base}/api/admin/news/llm-providers"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(providers.is_array());
    assert_eq!(
        client
            .put(format!("{base}/api/admin/news/settings"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "llm_provider": "not-configured" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    let refresh = client
        .post(format!("{base}/api/admin/news/refresh"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(refresh.status(), StatusCode::ACCEPTED);
    let refresh: Value = refresh.json().await.unwrap();
    assert_eq!(refresh["accepted"], true);
    assert!(refresh["run_id"].is_null() || refresh["run_id"].as_i64().is_some());
    let active_run = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let response = client
                .get(format!("{base}/api/admin/news/runs/latest"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap();
            let value: Value = response.json().await.unwrap();
            if value["status"] == "running" {
                break value;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the manual refresh should start and remain active while the RSS feed is gated");
    let joined_refresh: Value = client
        .post(format!("{base}/api/admin/news/refresh"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(joined_refresh["run_id"], active_run["id"]);
    feed_release.notify_one();
    let run = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let response = client
                .get(format!("{base}/api/admin/news/runs/latest"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap();
            let value: Value = response.json().await.unwrap();
            if value["status"] == "done" {
                break value;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("refresh request should be consumed by the startup scheduler");
    assert_eq!(run["trigger"], "manual");
    assert_eq!(run["id"], active_run["id"]);

    assert_eq!(
        client
            .delete(format!("{base}/api/admin/news/sources/{created_source_id}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    tokio::time::timeout(Duration::from_secs(2), lifecycle.shutdown())
        .await
        .expect("lifecycle shutdown should finish without active sessions");
    assert!(lifecycle.stopping().is_cancelled());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        client
            .post(format!("{base}/api/admin/news/refresh"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    let latest: Value = client
        .get(format!("{base}/api/admin/news/runs/latest"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(latest["id"], run["id"]);

    server.abort();
    feed_server.abort();
    let _ = std::fs::remove_dir_all(temp_dir);
}
