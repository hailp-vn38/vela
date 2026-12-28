use std::time::Duration;

use serde_json::Value;

use crate::{Card, Item, Page, Track, TrackId};

pub(super) fn collect_renderers<'a>(root: &'a Value, name: &str, out: &mut Vec<&'a Value>) {
    match root {
        Value::Object(object) => {
            if let Some(renderer) = object.get(name) {
                out.push(renderer);
            }
            for value in object.values() {
                collect_renderers(value, name, out);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_renderers(value, name, out);
            }
        }
        _ => {}
    }
}

pub(super) fn text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let runs = value.get("runs")?.as_array()?;
    let text = runs
        .iter()
        .filter_map(|run| run.get("text").and_then(Value::as_str))
        .collect::<String>();
    (!text.is_empty()).then_some(text)
}

pub(super) fn item(renderer: &Value) -> Option<Item> {
    if let Some(track) = track(renderer) {
        return Some(Item::Track(track));
    }
    let (id, kind) = browse_target(renderer)?;
    let card = Card {
        id,
        title: title(renderer)?,
        subtitle: subtitle(renderer),
        cover_url: cover_url(renderer),
    };
    match kind {
        "ALBUM" => Some(Item::Album(card)),
        "PLAYLIST" => Some(Item::Playlist(card)),
        "ARTIST" => Some(Item::Artist(card)),
        _ => None,
    }
}

pub(super) fn track(renderer: &Value) -> Option<Track> {
    let id = renderer
        .pointer("/playlistItemData/videoId")
        .and_then(Value::as_str)
        .or_else(|| renderer.get("videoId").and_then(Value::as_str))
        .or_else(|| {
            let mut endpoints = Vec::new();
            collect_renderers(renderer, "watchEndpoint", &mut endpoints);
            endpoints
                .first()
                .and_then(|endpoint| endpoint.get("videoId"))
                .and_then(Value::as_str)
        })?;
    let title = title(renderer)?;
    let mut artists = Vec::new();
    let mut album = None;
    collect_linked_names(renderer, &mut artists, &mut album);
    Some(Track {
        id: TrackId::from(id),
        title,
        artists,
        album,
        duration: duration(renderer),
        cover_url: cover_url(renderer),
    })
}

pub(super) fn page_title(root: &Value, fallback: &str) -> String {
    for name in [
        "musicResponsiveHeaderRenderer",
        "musicImmersiveHeaderRenderer",
        "musicDetailHeaderRenderer",
    ] {
        let mut renderers = Vec::new();
        collect_renderers(root, name, &mut renderers);
        if let Some(title) = renderers
            .first()
            .and_then(|renderer| renderer.get("title"))
            .and_then(text)
        {
            return title;
        }
    }
    fallback.to_owned()
}

pub(super) fn continuation(root: &Value) -> Option<String> {
    find_string_under_key(root, "continuation")
}

pub(super) fn page(root: &Value, fallback_title: &str) -> Page {
    let mut items = Vec::new();
    for name in [
        "musicResponsiveListItemRenderer",
        "playlistPanelVideoRenderer",
        "musicTwoRowItemRenderer",
        "musicCardShelfRenderer",
    ] {
        let mut renderers = Vec::new();
        collect_renderers(root, name, &mut renderers);
        items.extend(renderers.into_iter().filter_map(item));
    }
    Page {
        title: page_title(root, fallback_title),
        items,
        continuation: continuation(root),
    }
}

fn title(renderer: &Value) -> Option<String> {
    if let Some(columns) = renderer.get("flexColumns").and_then(Value::as_array)
        && let Some(text) = columns
            .first()?
            .pointer("/musicResponsiveListItemFlexColumnRenderer/text")
            .and_then(text)
    {
        return Some(text);
    }
    for key in ["title", "headline"] {
        if let Some(text) = renderer.get(key).and_then(text) {
            return Some(text);
        }
    }
    None
}

fn subtitle(renderer: &Value) -> Option<String> {
    if let Some(subtitle) = renderer.get("subtitle").and_then(text) {
        return Some(subtitle);
    }
    let columns = renderer.get("flexColumns")?.as_array()?;
    let column = columns
        .get(1)?
        .get("musicResponsiveListItemFlexColumnRenderer")?;
    text(column.get("text")?)
}

fn browse_target(renderer: &Value) -> Option<(String, &'static str)> {
    let endpoint = renderer.get("navigationEndpoint")?;
    let browse = endpoint.get("browseEndpoint").unwrap_or(endpoint);
    let id = browse.get("browseId")?.as_str()?.to_owned();
    let kind = browse
        .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
        .and_then(Value::as_str)
        .unwrap_or("");
    let kind = if kind.contains("ALBUM") {
        "ALBUM"
    } else if kind.contains("PLAYLIST") {
        "PLAYLIST"
    } else if kind.contains("ARTIST") {
        "ARTIST"
    } else {
        return None;
    };
    Some((id, kind))
}

fn collect_linked_names(renderer: &Value, artists: &mut Vec<String>, album: &mut Option<String>) {
    match renderer {
        Value::Object(object) => {
            if let Some(runs) = object.get("runs").and_then(Value::as_array) {
                for run in runs {
                    let Some(name) = run.get("text").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(page_type) = run
                        .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                        .and_then(Value::as_str)
                    else {
                        continue;
                    };
                    if page_type.contains("ALBUM") {
                        *album = Some(name.to_owned());
                    } else if page_type.contains("ARTIST")
                        && !artists.iter().any(|artist| artist == name)
                    {
                        artists.push(name.to_owned());
                    }
                }
            }
            for value in object.values() {
                collect_linked_names(value, artists, album);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_linked_names(value, artists, album);
            }
        }
        _ => {}
    }
}

fn duration(renderer: &Value) -> Option<Duration> {
    find_duration(renderer)
}

fn find_duration(value: &Value) -> Option<Duration> {
    match value {
        Value::Object(object) => {
            if let Some(text) = object.get("text").and_then(Value::as_str)
                && let Some(duration) = parse_duration(text)
            {
                return Some(duration);
            }
            object.values().find_map(find_duration)
        }
        Value::Array(values) => values.iter().find_map(find_duration),
        _ => None,
    }
}

fn parse_duration(text: &str) -> Option<Duration> {
    let parts = text.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut seconds = 0u64;
    for part in parts {
        seconds = seconds.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    Some(Duration::from_secs(seconds))
}

fn cover_url(renderer: &Value) -> Option<String> {
    let mut thumbnails = Vec::new();
    collect_thumbnails(renderer, &mut thumbnails);
    let (_, url) = thumbnails.into_iter().max_by_key(|(size, _)| *size)?;
    let Some(index) = url.rfind("=w") else {
        return Some(url);
    };
    Some(format!("{}=w544-h544", &url[..index]))
}

fn collect_thumbnails(value: &Value, out: &mut Vec<(u64, String)>) {
    match value {
        Value::Object(object) => {
            if let (Some(url), Some(width), Some(height)) = (
                object.get("url").and_then(Value::as_str),
                object.get("width").and_then(Value::as_u64),
                object.get("height").and_then(Value::as_u64),
            ) {
                out.push((width.saturating_mul(height), url.to_owned()));
            }
            for value in object.values() {
                collect_thumbnails(value, out);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_thumbnails(value, out);
            }
        }
        _ => {}
    }
}

fn find_string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    match value {
        Value::Object(object) => object
            .get(key)
            .and_then(Value::as_str)
            .or_else(|| object.values().find_map(|value| find_string(value, key))),
        Value::Array(values) => values.iter().find_map(|value| find_string(value, key)),
        _ => None,
    }
}

fn find_string_under_key(value: &Value, key: &str) -> Option<String> {
    find_string(value, key).map(str::to_owned)
}
