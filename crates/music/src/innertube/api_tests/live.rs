use serde_json::json;

use crate::{Catalog, Item, SearchKind, innertube::api::Api};

#[tokio::test]
#[ignore = "sends a live anonymous request to YouTube Music"]
async fn live_home_and_browse_request_succeed() {
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Api::new(reqwest::Client::new(), cache_dir.path().to_path_buf());

    let response = api
        .post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();

    assert!(response.is_object());
}

#[tokio::test]
#[ignore = "sends a live anonymous search request to YouTube Music"]
async fn live_search_returns_son_tung_track_ids() {
    let cache_dir = tempfile::tempdir().unwrap();
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36")
        .build()
        .unwrap();
    let catalog = Catalog::new(http, cache_dir.path().to_path_buf());

    let items = catalog.search("Sơn Tùng", SearchKind::Songs).await.unwrap();

    assert!(
        items
            .iter()
            .any(|item| { matches!(item, Item::Track(track) if track.id.0.len() == 11) })
    );
}
