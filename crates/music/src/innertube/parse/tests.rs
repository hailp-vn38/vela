use std::time::Duration;

use crate::{Item, TrackId};

#[test]
fn parses_vietnamese_song_search_result() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/search-songs.json")).unwrap();

    let items = super::search::parse(&response, crate::SearchKind::Songs);
    let Some(Item::Track(track)) = items.first() else {
        panic!("expected a track from the song search fixture");
    };

    assert_eq!(track.id, TrackId::from("qHpE45b4INk"));
    assert_eq!(track.title, "Nơi Này Có Anh");
    assert_eq!(track.artists, ["Sơn Tùng M-TP"]);
    assert_eq!(track.album.as_deref(), Some("Nơi Này Có Anh"));
    assert_eq!(track.duration, Some(Duration::from_secs(261)));
    assert!(track.cover_url.as_deref().unwrap().contains("=w544-h544"));
}

#[test]
fn parses_multiple_item_kinds_from_all_search() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/search-all.json")).unwrap();

    let items = super::search::parse(&response, crate::SearchKind::All);
    assert!(items.iter().any(|item| matches!(item, Item::Track(_))));
    assert!(items.iter().any(|item| matches!(item, Item::Album(_))));
    assert!(items.iter().any(|item| matches!(item, Item::Playlist(_))));
    assert!(items.iter().any(|item| matches!(item, Item::Artist(_))));
}

#[test]
fn parses_vietnamese_album_tracks() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/album.json")).unwrap();

    let page = super::album::parse(&response);
    assert_eq!(page.title, "Nơi Này Có Anh");
    assert!(
        page.items.iter().any(|item| {
            matches!(item, Item::Track(track) if track.title == "Nơi Này Có Anh")
        })
    );
}

#[test]
fn parses_vietnamese_playlist_and_continuation() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/playlist.json")).unwrap();

    let page = super::playlist::parse(&response);
    assert_eq!(page.title, "Tổng hợp Sơn Tùng M-TP");
    assert!(page.continuation.is_some());
    assert!(!page.items.is_empty());
}

#[test]
fn parses_vietnamese_artist_tracks() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/artist.json")).unwrap();

    let page = super::artist::parse(&response);
    assert!(page.title.contains("Sơn Tùng"));
    assert!(page.items.iter().any(|item| matches!(item, Item::Track(_))));
}

#[test]
fn parses_home_recommendations() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/home.json")).unwrap();

    let page = super::home::parse(&response);
    assert!(page.items.iter().any(
        |item| matches!(item, Item::Track(track) if track.title == "KẺ SAY TÌNH - SKYNote 2025")
    ));
}

#[test]
fn parses_vietnamese_charts() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/charts.json")).unwrap();

    let page = super::charts::parse(&response);
    assert!(page.title.contains("Bảng xếp hạng"));
    assert!(
        page.items
            .iter()
            .any(|item| matches!(item, Item::Playlist(_)))
    );
}

#[test]
fn parses_radio_queue_tracks() {
    let response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/radio.json")).unwrap();

    let tracks = super::radio::parse(&response);
    assert_eq!(
        tracks.first().map(|track| track.title.as_str()),
        Some("Chúng Ta Của Hiện Tại")
    );
}

#[test]
fn parses_lyrics_tab_and_plain_text() {
    let next: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/radio.json")).unwrap();
    let lyrics: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/lyrics.json")).unwrap();

    assert_eq!(
        super::lyrics::browse_id(&next).as_deref(),
        Some("MPLYt_wu5shzfVUs3-1")
    );
    assert_eq!(
        super::lyrics::text(&lyrics).as_deref(),
        Some("Em là ai từ đâu bước đến")
    );
}

#[test]
fn malformed_search_rows_are_skipped_without_losing_valid_tracks() {
    let mut response: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/search-songs.json")).unwrap();
    response["contents"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"musicResponsiveListItemRenderer": {}}));

    let items = super::search::parse(&response, crate::SearchKind::Songs);
    assert_eq!(items.len(), 1);
}
