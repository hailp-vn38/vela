//! Các hàm bóc tách ngữ nghĩa cấp cao từ trang HTML (bài viết, liên kết, chuyên mục).

use serde_json::{Value, json};

use super::metadata::extract_metadata;
use super::parser::{clean_noise_tags, find_elements, find_open_tags, get_attr};
use super::text::{resolve_url, strip_tags};

/// Chọn vùng HTML chứa nội dung chính của bài viết (`<article>`, `<main>`, hoặc `<body>`).
pub fn locate_article_region(html: &str) -> String {
    let articles = find_elements(html, "article");
    if let Some((_, inner)) = articles.iter().find(|(attrs, _)| {
        get_attr(attrs, "id").is_some_and(|id| id.contains("article"))
            || get_attr(attrs, "class").is_some_and(|c| c.contains("content-main"))
    }) {
        return inner.clone();
    }
    if let Some((_, inner)) = articles.into_iter().find(|(_, inner)| inner.len() > 200) {
        return inner;
    }
    if let Some((_, inner)) = find_elements(html, "main").into_iter().next() {
        return inner;
    }
    if let Some((_, inner)) = find_elements(html, "body").into_iter().next() {
        return inner;
    }
    html.to_string()
}

/// Kết quả bóc tách bài viết có cấu trúc từ HTML.
#[derive(Debug, Clone)]
pub struct ExtractedArticle {
    pub title: String,
    pub sapo: String,
    pub sections: Vec<String>,
    pub images: Vec<Value>,
}

/// Trích xuất bài viết có cấu trúc từ HTML.
pub fn extract_article(html: &str) -> ExtractedArticle {
    let meta = extract_metadata(html);
    let region = clean_noise_tags(&locate_article_region(html));

    let h1_title = find_elements(&region, "h1")
        .into_iter()
        .map(|(_, inner)| strip_tags(&inner))
        .find(|t| !t.is_empty())
        .or_else(|| {
            find_elements(html, "h1")
                .into_iter()
                .map(|(_, inner)| strip_tags(&inner))
                .find(|t| !t.is_empty())
        })
        .or_else(|| {
            meta.get("title")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();

    let sapo = find_elements(&region, "h2")
        .into_iter()
        .map(|(_, inner)| strip_tags(&inner))
        .find(|t| !t.is_empty())
        .or_else(|| {
            meta.get("description")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();

    let mut sections: Vec<String> = Vec::new();
    let mut push_unique = |line: String| {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed == "Lưu bài viết thành công"
            || trimmed.starts_with("Bạn có thể xem lại bài viết đã lưu")
            || trimmed == "Bấm xem >>"
        {
            return;
        }
        if !sections.iter().any(|existing| existing == trimmed) {
            sections.push(trimmed.to_string());
        }
    };

    for (attrs, inner) in find_elements(&region, "h2") {
        let text = strip_tags(&inner);
        let is_sapo = get_attr(&attrs, "id").is_some_and(|id| id.contains("sapo")) || text == sapo;
        if !text.is_empty() && !is_sapo {
            push_unique(format!("## {text}"));
        }
    }
    for (_, inner) in find_elements(&region, "h3") {
        let text = strip_tags(&inner);
        if !text.is_empty() {
            push_unique(format!("### {text}"));
        }
    }
    for (_, inner) in find_elements(&region, "p") {
        let text = strip_tags(&inner);
        if !text.is_empty() && text != h1_title && text != sapo {
            push_unique(text);
        }
    }
    for (_, inner) in find_elements(&region, "li") {
        let text = strip_tags(&inner);
        if !text.is_empty() {
            push_unique(format!("- {text}"));
        }
    }

    let mut images = Vec::new();
    for attrs in find_open_tags(&region, "img") {
        let url = get_attr(&attrs, "data-original")
            .or_else(|| get_attr(&attrs, "data-src"))
            .or_else(|| get_attr(&attrs, "src"))
            .unwrap_or_default();
        if url.is_empty()
            || url.starts_with("data:image/")
            || url.contains("in-image-close")
            || url.contains("logo")
            || url.contains("loading.gif")
        {
            continue;
        }
        let alt = get_attr(&attrs, "alt").unwrap_or_default();
        images.push(json!({"alt": alt, "url": url}));
    }

    ExtractedArticle {
        title: h1_title,
        sapo,
        sections,
        images,
    }
}

/// Trích xuất các liên kết `<a href="...">text</a>` từ vùng bài viết hoặc toàn trang.
pub fn extract_links(html: &str, base_url: &str, article_only: bool, limit: usize) -> Vec<Value> {
    let target = if article_only {
        clean_noise_tags(&locate_article_region(html))
    } else {
        clean_noise_tags(html)
    };
    let mut links = Vec::new();
    let mut seen = Vec::new();
    for (attrs, inner) in find_elements(&target, "a") {
        let Some(raw_href) = get_attr(&attrs, "href") else {
            continue;
        };
        let Some(url) = resolve_url(base_url, &raw_href) else {
            continue;
        };
        let text = strip_tags(&inner);
        let title_attr = get_attr(&attrs, "title").unwrap_or_default();
        let label = if !text.is_empty() && text != "Bấm xem >>" {
            text
        } else if !title_attr.is_empty() {
            title_attr
        } else {
            continue;
        };
        if seen.iter().any(|u| u == &url) {
            continue;
        }
        seen.push(url.clone());
        links.push(json!({"text": label, "url": url}));
        if links.len() >= limit {
            break;
        }
    }
    links
}

/// Trích xuất danh sách các mục tin (`title`, `url`, `snippet`) trên trang chuyên mục / trang chủ.
pub fn extract_feed_items(html: &str, base_url: &str, limit: usize) -> Vec<Value> {
    let cleaned = clean_noise_tags(html);
    let mut items = Vec::new();
    let mut seen_urls = Vec::new();

    for (_, article_inner) in find_elements(&cleaned, "article") {
        let mut found_title = String::new();
        let mut found_url = String::new();

        for h_tag in ["h1", "h2", "h3", "h4"] {
            for (_, h_inner) in find_elements(&article_inner, h_tag) {
                for (a_attrs, a_inner) in find_elements(&h_inner, "a") {
                    if let Some(href) =
                        get_attr(&a_attrs, "href").and_then(|h| resolve_url(base_url, &h))
                    {
                        let t = strip_tags(&a_inner);
                        let title = if !t.is_empty() {
                            t
                        } else {
                            get_attr(&a_attrs, "title").unwrap_or_default()
                        };
                        if !title.is_empty() {
                            found_title = title;
                            found_url = href;
                            break;
                        }
                    }
                }
                if !found_url.is_empty() {
                    break;
                }
            }
            if !found_url.is_empty() {
                break;
            }
        }

        if found_url.is_empty() || seen_urls.iter().any(|u| u == &found_url) {
            continue;
        }

        let snippet = find_elements(&article_inner, "p")
            .into_iter()
            .map(|(_, p_inner)| strip_tags(&p_inner))
            .find(|text| !text.is_empty() && text != &found_title)
            .unwrap_or_default();

        seen_urls.push(found_url.clone());
        items.push(json!({
            "title": found_title,
            "url": found_url,
            "snippet": snippet,
        }));
        if items.len() >= limit {
            break;
        }
    }
    items
}
