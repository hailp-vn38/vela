//! Trích xuất metadata trang HTML.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::parser::{find_elements, find_open_tags, get_attr};
use super::text::{decode_html_entities, strip_tags};

/// Trích xuất metadata từ HTML (`<title>`, `<meta>`, `<link rel="canonical">`, JSON-LD).
pub fn extract_metadata(html: &str) -> Value {
    let title = find_elements(html, "title")
        .into_iter()
        .next()
        .map(|(_, inner)| strip_tags(&inner))
        .unwrap_or_default();

    let mut meta_map: HashMap<String, String> = HashMap::new();
    for attrs in find_open_tags(html, "meta") {
        let key = get_attr(&attrs, "property")
            .or_else(|| get_attr(&attrs, "name"))
            .or_else(|| get_attr(&attrs, "itemprop"));
        let content = get_attr(&attrs, "content");
        if let (Some(k), Some(v)) = (key, content) {
            if !v.is_empty() {
                meta_map.entry(k.to_ascii_lowercase()).or_insert(v);
            }
        }
    }

    let canonical = find_open_tags(html, "link")
        .into_iter()
        .find(|a| get_attr(a, "rel").is_some_and(|r| r.eq_ignore_ascii_case("canonical")))
        .and_then(|a| get_attr(&a, "href"));

    let mut ld_headlines = Vec::new();
    let mut ld_descriptions = Vec::new();
    let mut ld_authors = Vec::new();
    let mut ld_dates = Vec::new();
    for (attrs, inner) in find_elements(html, "script") {
        let is_ld =
            get_attr(&attrs, "type").is_some_and(|t| t.to_ascii_lowercase().contains("ld+json"));
        if !is_ld {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(inner.trim()) {
            if let Some(h) = val.get("headline").and_then(Value::as_str) {
                ld_headlines.push(decode_html_entities(h.trim()));
            }
            if let Some(d) = val.get("description").and_then(Value::as_str) {
                ld_descriptions.push(decode_html_entities(d.trim()));
            }
            if let Some(dt) = val.get("datePublished").and_then(Value::as_str) {
                ld_dates.push(dt.trim().to_string());
            }
            if let Some(author) = val.get("author") {
                if let Some(name) = author.get("name").and_then(Value::as_str) {
                    ld_authors.push(decode_html_entities(name.trim()));
                } else if let Some(s) = author.as_str() {
                    ld_authors.push(decode_html_entities(s.trim()));
                }
            }
        }
    }

    let origin_data_src = find_elements(html, "span")
        .into_iter()
        .find(|(attrs, _)| {
            get_attr(attrs, "id")
                .is_some_and(|id| id == "url_origin_full" || id == "origin_name_full")
        })
        .and_then(|(attrs, _)| get_attr(&attrs, "data-src"));

    json!({
        "title": if !title.is_empty() { Some(title) } else { meta_map.get("og:title").cloned() },
        "og_title": meta_map.get("og:title"),
        "description": meta_map.get("description").or_else(|| meta_map.get("og:description")),
        "site_name": meta_map.get("og:site_name"),
        "keywords": meta_map.get("keywords").or_else(|| meta_map.get("news_keywords")),
        "canonical_url": canonical.or_else(|| meta_map.get("og:url").cloned()),
        "published_at": meta_map.get("pubdate")
            .or_else(|| meta_map.get("datepublished"))
            .cloned()
            .or_else(|| ld_dates.into_iter().next()),
        "author": meta_map.get("author").cloned().or_else(|| ld_authors.into_iter().next()),
        "ld_headline": ld_headlines.into_iter().next(),
        "ld_description": ld_descriptions.into_iter().next(),
        "origin_data_src": origin_data_src,
    })
}
