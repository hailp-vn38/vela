use std::{
    collections::{HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::Duration,
};

use reqwest::Client;
use tokio::task::JoinSet;

use crate::{
    Card, Catalog, CatalogError, Item, Page, Target, Track,
    cover::{cover_color, fetch_cover},
};

/// Mỗi kệ của màn Khám phá có tối đa ngần này bìa.
const SHELF: usize = 10;
const ART_TIMEOUT: Duration = Duration::from_secs(15);

/// Một bìa trên kệ.
pub struct Sleeve {
    pub target: Target,
    pub title: String,
    pub subtitle: String,
    /// Ảnh vuông XRGB8888 đã nằm trên đĩa, và màu nền hợp với nó.
    pub art: Option<(PathBuf, u32)>,
}

/// Nội dung màn Khám phá. `picks` và `chart` có sẵn các bài; danh sách khác phải mở bằng `Catalog::open`.
pub struct Explore {
    pub picks: Sleeve,
    pub picks_tracks: Vec<Track>,
    pub chart: Sleeve,
    pub chart_tracks: Vec<Track>,
    pub lists: Vec<Sleeve>,
    pub artists: Vec<Sleeve>,
}

/// Tải trang chủ, bảng xếp hạng và ảnh bìa `side`×`side` vào `dir`. Ảnh không còn dùng trong `dir` bị xóa.
pub async fn explore(
    catalog: &Catalog,
    http: &Client,
    dir: &Path,
    side: usize,
) -> Result<Explore, CatalogError> {
    let (home, charts) = tokio::join!(catalog.open(&Target::Home), catalog.open(&Target::Charts));
    let (home, charts) = (home?, charts?);
    let more = match &home.continuation {
        Some(next) => catalog.more(next).await?.items,
        None => Vec::new(),
    };
    let chart = top_chart(&charts);
    let chart_tracks = match &chart {
        Some(card) => tracks(catalog.open(&Target::Playlist(card.id.clone())).await?),
        None => Vec::new(),
    };
    let (lists, artists) = shelves(more, charts);
    let picks_tracks = tracks(home);

    let first_cover = |tracks: &[Track]| tracks.iter().find_map(|track| track.cover_url.clone());
    let mut cards = vec![
        (
            Target::Home,
            Card {
                id: String::new(),
                title: "Chọn nhanh".into(),
                subtitle: Some("Gợi ý cho hôm nay".into()),
                cover_url: first_cover(&picks_tracks),
            },
        ),
        (
            Target::Charts,
            Card {
                id: String::new(),
                title: chart.map_or_else(|| "Thịnh hành".into(), |card| card.title),
                subtitle: Some("Bảng xếp hạng".into()),
                cover_url: first_cover(&chart_tracks),
            },
        ),
    ];
    let split = cards.len() + lists.len();
    cards.extend(lists);
    cards.extend(artists);
    let mut sleeves = with_art(cards, http, dir, side).await;
    let artists = sleeves.split_off(split);
    let lists = sleeves.split_off(2);
    let chart = sleeves.remove(1);
    let picks = sleeves.remove(0);
    Ok(Explore {
        picks,
        picks_tracks,
        chart,
        chart_tracks,
        lists,
        artists,
    })
}

/// Các bài trong một trang.
pub fn tracks(page: Page) -> Vec<Track> {
    page.items
        .into_iter()
        .filter_map(|item| match item {
            Item::Track(track) => Some(track),
            _ => None,
        })
        .collect()
}

/// Bảng 100 bài của nước mình; không có thì bảng đầu tiên.
fn top_chart(charts: &Page) -> Option<Card> {
    let lists = || {
        charts.items.iter().filter_map(|item| match item {
            Item::Playlist(card) => Some(card),
            _ => None,
        })
    };
    lists()
        .find(|card| card.title.contains("100"))
        .or_else(|| lists().next())
        .cloned()
}

type Shelf = Vec<(Target, Card)>;

/// Danh sách gợi ý (không lấy các bảng xếp hạng) và nghệ sĩ đang lên.
fn shelves(more: Vec<Item>, charts: Page) -> (Shelf, Shelf) {
    let is_chart = |card: &Card| {
        let subtitle = card.subtitle.as_deref().unwrap_or_default();
        subtitle.starts_with("Bảng xếp hạng")
    };
    let mut seen = HashSet::new();
    let (mut lists, mut albums) = (Vec::new(), Vec::new());
    for item in more {
        match item {
            Item::Playlist(card) if !is_chart(&card) && seen.insert(card.id.clone()) => {
                lists.push((Target::Playlist(card.id.clone()), card));
            }
            Item::Album(card) if seen.insert(card.id.clone()) => {
                albums.push((Target::Album(card.id.clone()), card));
            }
            _ => {}
        }
    }
    lists.extend(albums);
    lists.truncate(SHELF - 1); // chỗ còn lại dành cho "Chọn nhanh"
    let artists = charts
        .items
        .into_iter()
        .filter_map(|item| match item {
            Item::Artist(card) => Some((Target::Artist(card.id.clone()), card)),
            _ => None,
        })
        .take(SHELF)
        .collect();
    (lists, artists)
}

async fn with_art(
    cards: Vec<(Target, Card)>,
    http: &Client,
    dir: &Path,
    side: usize,
) -> Vec<Sleeve> {
    let _ = std::fs::create_dir_all(dir);
    let mut jobs = JoinSet::new();
    for (index, (_, card)) in cards.iter().enumerate() {
        if let Some(url) = card.cover_url.clone() {
            let (http, dir) = (http.clone(), dir.to_owned());
            jobs.spawn(async move { (index, art(&http, &url, &dir, side).await) });
        }
    }
    let mut arts = vec![None; cards.len()];
    while let Some(done) = jobs.join_next().await {
        if let Ok((index, art)) = done {
            arts[index] = art;
        }
    }
    let used: HashSet<&PathBuf> = arts.iter().flatten().map(|(path, _)| path).collect();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !used.contains(&entry.path()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    cards
        .into_iter()
        .zip(arts)
        .map(|((target, card), art)| Sleeve {
            target,
            title: card.title,
            subtitle: card.subtitle.unwrap_or_default().replace('\u{a0}', " "),
            art,
        })
        .collect()
}

async fn art(http: &Client, url: &str, dir: &Path, side: usize) -> Option<(PathBuf, u32)> {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    let path = dir.join(format!("{:016x}.raw", hasher.finish()));
    if let Ok(pixels) = std::fs::read(&path)
        && pixels.len() == side * side * 4
    {
        return Some((path, cover_color(&pixels)));
    }
    let fetch = fetch_cover(http, url, side);
    let pixels = tokio::time::timeout(ART_TIMEOUT, fetch).await.ok()??;
    std::fs::write(&path, &pixels).ok()?;
    Some((path, cover_color(&pixels)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str) -> Card {
        Card {
            id: id.into(),
            title: format!("tên {id}"),
            subtitle: None,
            cover_url: None,
        }
    }

    fn page(items: Vec<Item>) -> Page {
        Page {
            title: String::new(),
            items,
            continuation: None,
        }
    }

    fn ids(shelf: &[(Target, Card)]) -> Vec<&str> {
        shelf.iter().map(|(_, card)| card.id.as_str()).collect()
    }

    #[test]
    fn picks_the_top_100_or_the_first_chart() {
        let charts = page(vec![
            Item::Artist(card("a")),
            Item::Playlist(card("20")),
            Item::Playlist(card("100")),
        ]);
        assert_eq!(top_chart(&charts).unwrap().id, "100");
        let charts = page(vec![
            Item::Playlist(card("ngày")),
            Item::Playlist(card("20")),
        ]);
        assert_eq!(top_chart(&charts).unwrap().id, "ngày");
        assert!(top_chart(&page(Vec::new())).is_none());
    }

    #[test]
    fn suggestions_skip_charts_and_put_playlists_before_albums() {
        let mut top = card("top");
        top.subtitle = Some("Bảng xếp hạng • YouTube".into());
        let more = vec![
            Item::Album(card("album")),
            Item::Playlist(top),
            Item::Playlist(card("mới")),
            Item::Playlist(card("mới")),
        ];
        let (lists, artists) = shelves(more, page(vec![Item::Artist(card("ca sĩ"))]));
        assert_eq!(ids(&lists), ["mới", "album"]);
        assert_eq!(ids(&artists), ["ca sĩ"]);
    }

    #[tokio::test]
    async fn drops_art_that_is_no_longer_used() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cu.raw"), b"x").unwrap();
        let cards = vec![(Target::Home, card("a"))];
        let sleeves = with_art(cards, &Client::new(), dir.path(), 2).await;
        assert!(sleeves[0].art.is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
