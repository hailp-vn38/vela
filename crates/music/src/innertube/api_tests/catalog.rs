use serde_json::Value;

use super::support::{LocalServer, Response, homepage};
use crate::{Catalog, Item, SearchKind, Target, TrackId};

#[tokio::test]
async fn catalog_requests_parse_offline_fixtures() {
    let server = LocalServer::start(vec![
        homepage(),
        Response::json(
            200,
            include_str!("../../../tests/fixtures/search-songs.json"),
        ),
        Response::json(200, include_str!("../../../tests/fixtures/album.json")),
        Response::json(200, include_str!("../../../tests/fixtures/playlist.json")),
        Response::json(200, include_str!("../../../tests/fixtures/artist.json")),
        Response::json(200, include_str!("../../../tests/fixtures/home.json")),
        Response::json(200, include_str!("../../../tests/fixtures/charts.json")),
        Response::json(200, include_str!("../../../tests/fixtures/radio.json")),
        Response::json(200, include_str!("../../../tests/fixtures/radio.json")),
        Response::json(200, include_str!("../../../tests/fixtures/lyrics.json")),
        Response::json(
            200,
            include_str!("../../../tests/fixtures/search-songs.json"),
        ),
    ])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let http = reqwest::Client::builder()
        .user_agent("music-catalog-tests")
        .build()
        .unwrap();
    let catalog = Catalog::with_base_url(
        http,
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    let items = catalog.search("Sơn Tùng", SearchKind::Songs).await.unwrap();
    assert!(matches!(items.first(), Some(Item::Track(track)) if track.id.0 == "qHpE45b4INk"));

    let album = catalog
        .open(&Target::Album("MPREb_wu5shzfVUs3".into()))
        .await
        .unwrap();
    assert_eq!(album.title, "Nơi Này Có Anh");

    let playlist = catalog
        .open(&Target::Playlist(
            "VLPLW4XEF-pjOXCHSJZf4eYK2P3gOxL6GOsC".into(),
        ))
        .await
        .unwrap();
    assert_eq!(playlist.title, "Tổng hợp Sơn Tùng M-TP");

    let artist = catalog
        .open(&Target::Artist("UC3muIvzjhubNpJ4Pn_0kCQw".into()))
        .await
        .unwrap();
    assert!(artist.title.contains("Sơn Tùng"));

    assert_eq!(
        catalog.open(&Target::Home).await.unwrap().title,
        "Trang chủ"
    );
    assert!(
        catalog
            .open(&Target::Charts)
            .await
            .unwrap()
            .title
            .contains("Bảng xếp hạng")
    );

    let radio = catalog.radio(&TrackId::from("qHpE45b4INk")).await.unwrap();
    assert!(
        radio
            .iter()
            .any(|track| track.title == "Chúng Ta Của Hiện Tại")
    );

    assert_eq!(
        catalog
            .lyrics_text(&TrackId::from("qHpE45b4INk"))
            .await
            .unwrap()
            .as_deref(),
        Some("Em là ai từ đâu bước đến")
    );

    catalog.search("Sơn Tùng", SearchKind::All).await.unwrap();

    let requests = server.finish().await;
    assert_eq!(requests.len(), 11);
    assert_eq!(requests[1].split_whitespace().next(), Some("POST"));
    let search: Value = request_body(&requests[1]);
    assert_eq!(search["query"], "Sơn Tùng");
    assert_eq!(search["params"], "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D");

    let album: Value = request_body(&requests[2]);
    assert_eq!(album["browseId"], "MPREb_wu5shzfVUs3");
    assert_eq!(
        request_body(&requests[3])["browseId"],
        "VLPLW4XEF-pjOXCHSJZf4eYK2P3gOxL6GOsC"
    );
    assert_eq!(
        request_body(&requests[4])["browseId"],
        "UC3muIvzjhubNpJ4Pn_0kCQw"
    );
    assert_eq!(request_body(&requests[5])["browseId"], "FEmusic_home");
    assert_eq!(request_body(&requests[6])["browseId"], "FEmusic_charts");
    let radio: Value = request_body(&requests[7]);
    assert_eq!(radio["videoId"], "qHpE45b4INk");
    assert_eq!(radio["playlistId"], "RDAMVMqHpE45b4INk");
    let lyrics_next: Value = request_body(&requests[8]);
    assert_eq!(lyrics_next["videoId"], "qHpE45b4INk");
    let lyrics_browse: Value = request_body(&requests[9]);
    assert_eq!(lyrics_browse["browseId"], "MPLYt_wu5shzfVUs3-1");
    let search_all: Value = request_body(&requests[10]);
    assert_eq!(search_all["query"], "Sơn Tùng");
    assert!(search_all.get("params").is_none());
}

#[tokio::test]
async fn search_categories_use_the_documented_params() {
    let server = LocalServer::start(vec![
        homepage(),
        Response::json(
            200,
            include_str!("../../../tests/fixtures/search-songs.json"),
        ),
        Response::json(
            200,
            include_str!("../../../tests/fixtures/search-songs.json"),
        ),
        Response::json(
            200,
            include_str!("../../../tests/fixtures/search-songs.json"),
        ),
    ])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    for kind in [
        SearchKind::Albums,
        SearchKind::Playlists,
        SearchKind::Artists,
    ] {
        catalog.search("Sơn Tùng", kind).await.unwrap();
    }

    let requests = server.finish().await;
    let params = requests[1..]
        .iter()
        .map(|request| request_body(request)["params"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        params,
        [
            "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D",
            "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D",
            "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D"
        ]
    );
}

fn request_body(request: &str) -> Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn track_id_is_constructible_from_borrowed_and_owned_strings() {
    assert_eq!(TrackId::from("video-id"), TrackId("video-id".to_owned()));
    assert_eq!(
        TrackId::from(String::from("video-id")),
        TrackId::from("video-id")
    );
}
