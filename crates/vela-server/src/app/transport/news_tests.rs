use crate::{
    app::{AppState, router_with_state},
    config::AppConfig,
    database::Database,
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
};
use ::news::{
    News, NewsConfig, Ports,
    test_support::{ArticleSeed, FakePages, insert_article},
};
use reqwest::StatusCode;
use serde_json::Value;
use std::sync::Arc;

#[tokio::test]
async fn only_enabled_devices_read_headlines_and_photos() {
    let directory = tempfile::tempdir().unwrap();
    let mut config: AppConfig = toml::from_str(
        "[server]\nbind = \"127.0.0.1:0\"\npublic_ws_url = \"ws://127.0.0.1:0/voice/v1/\"\n",
    )
    .unwrap();
    let path = directory.path().join("vela.db");
    config.database.url = format!("sqlite://{}?mode=rwc", path.display());
    let database = Database::connect(&config.database).await.unwrap();
    sqlx::query("INSERT INTO agents (key,name,enabled,created_at,updated_at) VALUES ('agent', 'Agent', 1, 1, 1)")
        .execute(database.pool())
        .await
        .unwrap();
    for (device_id, enabled) in [("panel", 1), ("disabled", 0)] {
        sqlx::query("INSERT INTO devices (device_id,agent_id,enabled,created_at,updated_at) VALUES (?, 1, ?, 1, 1)")
            .bind(device_id)
            .bind(enabled)
            .execute(database.pool())
            .await
            .unwrap();
    }

    let news = News::open(
        NewsConfig::new(directory.path().join("news.sqlite")),
        Ports {
            pages: Arc::new(FakePages::default()),
            llm: None,
        },
    )
    .unwrap();
    let source = news.sources().list().unwrap().remove(0);
    let id = insert_article(
        &news,
        ArticleSeed {
            source_id: source.id,
            url: "https://example.com/story".into(),
            title: "Story".into(),
            translated_title: None,
            translated_language: None,
            summary: "Summary".into(),
        },
    )
    .unwrap();

    let lifecycle = RuntimeLifecycle::from_config(&config);
    let mut state = AppState::from_provider_set_with_database_and_shutdown(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        lifecycle,
    );
    state.news = Some(news);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, router_with_state(state))
            .await
            .unwrap();
    });
    let client = reqwest::Client::new();
    let get = |path: String, device_id: Option<&str>| {
        let request = client.get(format!("{base}{path}"));
        match device_id {
            Some(device_id) => request.header("Device-Id", device_id),
            None => request,
        }
        .send()
    };

    for path in ["/voice/news".to_owned(), format!("/voice/news/photos/{id}")] {
        for (device_id, status) in [
            (None, StatusCode::BAD_REQUEST),
            (Some("unknown"), StatusCode::FORBIDDEN),
            (Some("disabled"), StatusCode::FORBIDDEN),
        ] {
            let response = get(path.clone(), device_id).await.unwrap();
            assert_eq!(response.status(), status, "{path} {device_id:?}");
        }
    }
    let response = get("/voice/news".into(), Some("panel")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    let item = &body["topics"][0]["items"][0];
    assert_eq!(item["id"], id);
    assert_eq!(item["title"], "Story");
    assert_eq!(item["has_image"], false);
    for (path, code) in [
        (format!("/voice/news/photos/{id}"), "no_photo"),
        ("/voice/news/photos/999999".into(), "not_found"),
    ] {
        let response = get(path, Some("panel")).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], code);
    }
    server.abort();
}
