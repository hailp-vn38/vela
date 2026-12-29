use std::time::Duration;

use jiff::{
    Timestamp,
    fmt::{rfc2822, temporal::Pieces},
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use reqwest::{Client, Response, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{NewsError, address};

const MAX_REDIRECTS: usize = 10;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedItem {
    pub url: String,
    pub title: String,
    pub summary: String,
    pub published_at: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
}

pub(crate) struct FeedClient {
    client: Client,
    allow_private_hosts: bool,
}

impl FeedClient {
    pub(crate) fn new(user_agent: &str, allow_private_hosts: bool) -> Result<Self, NewsError> {
        let client = Client::builder()
            .user_agent(user_agent)
            .redirect(Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .no_proxy()
            .dns_resolver(std::sync::Arc::new(address::GuardedResolver::new(
                allow_private_hosts,
            )))
            .build()
            .map_err(|_| NewsError::Feed("could not initialize HTTP client".into()))?;
        Ok(Self {
            client,
            allow_private_hosts,
        })
    }

    pub(crate) async fn fetch(&self, raw_url: &str) -> Result<Vec<FeedItem>, NewsError> {
        let (response, url) = self.get(raw_url).await?;
        let body = response
            .text()
            .await
            .map_err(|_| NewsError::Feed("response body could not be read".into()))?;
        let mut items = parse(&body, &url)?;
        for item in &mut items {
            item.url = address::checked_http_url(&item.url, self.allow_private_hosts).await?;
        }
        Ok(items)
    }

    pub(crate) async fn fetch_bytes(&self, raw_url: &str) -> Result<Vec<u8>, NewsError> {
        let (mut response, _) = self.get(raw_url).await?;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| NewsError::Feed("response body could not be read".into()))?
        {
            if body.len() + chunk.len() > MAX_IMAGE_BYTES {
                return Err(NewsError::Feed("image is too large".into()));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// Follows redirects, checking every address on the way.
    async fn get(&self, raw_url: &str) -> Result<(Response, Url), NewsError> {
        let validated = address::checked_http_url(raw_url, self.allow_private_hosts).await?;
        let mut url = Url::parse(&validated).map_err(|_| NewsError::InvalidUrl)?;

        for redirect_count in 0..=MAX_REDIRECTS {
            let response = self
                .client
                .get(url.clone())
                .send()
                .await
                .map_err(|_| NewsError::Feed("request failed".into()))?;
            if is_redirect(response.status()) {
                if redirect_count == MAX_REDIRECTS {
                    return Err(NewsError::Feed("too many redirects".into()));
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| NewsError::Feed("redirect has no valid location".into()))?;
                let next_url = url
                    .join(location)
                    .map_err(|_| NewsError::Feed("redirect location is invalid".into()))?;
                let validated =
                    address::checked_http_url(next_url.as_str(), self.allow_private_hosts).await?;
                url = Url::parse(&validated).map_err(|_| NewsError::InvalidUrl)?;
                continue;
            }
            if !response.status().is_success() {
                return Err(NewsError::FeedStatus(response.status().as_u16()));
            }
            return Ok((response, url));
        }
        Err(NewsError::Feed("too many redirects".into()))
    }
}

fn is_redirect(status: StatusCode) -> bool {
    status.is_redirection()
}

fn parse(xml: &str, base_url: &Url) -> Result<Vec<FeedItem>, NewsError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut items = Vec::new();
    let mut current: Option<RawItem> = None;
    let mut field: Option<String> = None;
    let mut text = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                let name = local_name(element.local_name().as_ref());
                if matches!(name.as_str(), "item" | "entry") {
                    current = Some(RawItem::default());
                    field = None;
                    text.clear();
                } else if let (Some(item), Some(image)) = (current.as_mut(), media_image(&element))
                {
                    item.image.get_or_insert(image);
                } else if name == "link" {
                    if let (Some(item), Some(href)) = (current.as_mut(), link_href(&element)) {
                        item.link = href;
                    }
                    field = Some(name);
                    text.clear();
                // `<media:title>` names the picture, not the article.
                } else if current.is_some()
                    && is_text_field(&name)
                    && !(name == "title"
                        && element.name().prefix().map(|prefix| prefix.into_inner())
                            == Some(b"media".as_slice()))
                {
                    field = Some(name);
                    text.clear();
                }
            }
            Ok(Event::Empty(element)) => {
                if let (Some(item), Some(href)) = (current.as_mut(), link_href(&element)) {
                    item.link = href;
                }
                if let (Some(item), Some(image)) = (current.as_mut(), media_image(&element)) {
                    item.image.get_or_insert(image);
                }
            }
            Ok(Event::Text(event)) if field.is_some() => {
                let decoded = event.xml10_content().map_err(|_| NewsError::InvalidFeed)?;
                let unescaped =
                    quick_xml::escape::unescape(&decoded).map_err(|_| NewsError::InvalidFeed)?;
                text.push_str(&unescaped);
            }
            Ok(Event::CData(event)) if field.is_some() => {
                text.push_str(&event.decode().map_err(|_| NewsError::InvalidFeed)?);
            }
            Ok(Event::GeneralRef(reference)) if field.is_some() => {
                if let Some(character) = reference
                    .resolve_char_ref()
                    .map_err(|_| NewsError::InvalidFeed)?
                {
                    text.push(character);
                } else {
                    let name = reference.decode().map_err(|_| NewsError::InvalidFeed)?;
                    let replacement = quick_xml::escape::resolve_predefined_entity(&name)
                        .ok_or(NewsError::InvalidFeed)?;
                    text.push_str(replacement);
                }
            }
            Ok(Event::End(element)) => {
                let name = local_name(element.local_name().as_ref());
                if let Some(active_field) = field.as_deref()
                    && active_field == name
                {
                    if let Some(item) = &mut current {
                        item.set_field(active_field, text.trim());
                    }
                    field = None;
                    text.clear();
                }
                if matches!(name.as_str(), "item" | "entry")
                    && let Some(raw) = current.take()
                    && let Some(item) = raw.finish(base_url)?
                {
                    items.push(item);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(NewsError::InvalidFeed),
        }
    }
    Ok(items)
}

fn link_href(element: &BytesStart<'_>) -> Option<String> {
    if element.local_name().as_ref() != b"link" {
        return None;
    }
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == b"href")
        .and_then(|attribute| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
        })
        .map(|value| value.into_owned())
}

/// Cover image declared by `<enclosure>`, `<media:content>`, `<media:thumbnail>` or `<itunes:image>`.
fn media_image(element: &BytesStart<'_>) -> Option<String> {
    let name = local_name(element.local_name().as_ref());
    if !matches!(
        name.as_str(),
        "enclosure" | "content" | "thumbnail" | "image"
    ) {
        return None;
    }
    let mut url = None;
    let mut kind = String::new();
    for attribute in element.attributes().flatten() {
        let key = local_name(attribute.key.local_name().as_ref());
        let Ok(value) = attribute.normalized_value(quick_xml::XmlVersion::Implicit1_0) else {
            continue;
        };
        match key.as_str() {
            "url" | "href" => url = Some(value.trim().to_owned()),
            "type" | "medium" => kind = value.to_ascii_lowercase(),
            _ => {}
        }
    }
    let url = url.filter(|url| !url.is_empty())?;
    let is_image = matches!(name.as_str(), "thumbnail" | "image")
        || kind.starts_with("image")
        || (kind.is_empty() && has_image_extension(&url));
    is_image.then_some(url)
}

fn has_image_extension(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".avif"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// First `<img src>` (or lazy `data-src`) inside the item's HTML description.
fn description_image(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<img")?;
    let end = lower[start..]
        .find('>')
        .map_or(lower.len(), |end| start + end);
    let tag = &html[start..end];
    let tag_lower = &lower[start..end];
    ["data-src=", "data-original=", "src="]
        .iter()
        .find_map(|attribute| {
            let at = tag_lower
                .match_indices(attribute)
                .find(|(index, _)| {
                    *index == 0 || tag_lower.as_bytes()[index - 1].is_ascii_whitespace()
                })?
                .0
                + attribute.len();
            let rest = &tag[at..];
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let value = rest[1..].split(quote).next()?.trim();
            (!value.is_empty() && !value.starts_with("data:")).then(|| value.to_owned())
        })
}

fn local_name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_ascii_lowercase()
}

fn is_text_field(name: &str) -> bool {
    matches!(
        name,
        "title"
            | "link"
            | "description"
            | "summary"
            | "encoded"
            | "pubdate"
            | "date"
            | "published"
            | "updated"
            | "guid"
            | "id"
    )
}

#[derive(Default)]
struct RawItem {
    title: String,
    link: String,
    guid: String,
    description: String,
    published_at: String,
    image: Option<String>,
}

impl RawItem {
    fn set_field(&mut self, field: &str, value: &str) {
        match field {
            "title" if self.title.is_empty() => self.title = value.to_owned(),
            "link" if self.link.is_empty() => self.link = value.to_owned(),
            "description" | "summary" | "encoded" if self.description.is_empty() => {
                self.description = value.to_owned();
            }
            "pubdate" | "date" | "published" | "updated" if self.published_at.is_empty() => {
                self.published_at = value.to_owned();
            }
            "guid" | "id" if self.guid.is_empty() => self.guid = value.to_owned(),
            _ => {}
        }
    }

    fn finish(self, base_url: &Url) -> Result<Option<FeedItem>, NewsError> {
        let raw_url = if self.link.trim().is_empty() {
            self.guid.trim()
        } else {
            self.link.trim()
        };
        if raw_url.is_empty() {
            return Ok(None);
        }
        let url = canonical_article_url(base_url, raw_url)?;
        let image_url = self
            .image
            .or_else(|| description_image(&self.description))
            .and_then(|image| base_url.join(&image).ok())
            .filter(|image| matches!(image.scheme(), "http" | "https"))
            .map(|image| image.to_string());
        let description = clean_description(&self.description);
        let title = if self.title.trim().is_empty() {
            truncate_chars(&description, 200)
        } else {
            self.title.trim().to_owned()
        };
        if title.is_empty() {
            return Ok(None);
        }
        let published_at = parse_date(&self.published_at);
        Ok(Some(FeedItem {
            url,
            title,
            summary: truncate_chars(&description, 2_000),
            published_at,
            image_url,
        }))
    }
}

fn canonical_article_url(base_url: &Url, raw_url: &str) -> Result<String, NewsError> {
    let mut url = base_url.join(raw_url).map_err(|_| NewsError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(NewsError::InvalidUrl);
    }
    url.set_fragment(None);
    let kept = url
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            !key.starts_with("utm_") && key != "fbclid" && key != "gclid"
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    url.set_query(None);
    if !kept.is_empty() {
        url.query_pairs_mut().extend_pairs(kept);
    }
    Ok(url.to_string())
}

fn clean_description(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut in_tag = false;
    for character in raw.chars() {
        match character {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn parse_date(value: &str) -> Option<String> {
    let value = value.trim();
    let (time, offset) = match rfc2822::parse(value) {
        Ok(date) => (date.timestamp(), date.offset()),
        Err(_) => (
            value.parse::<Timestamp>().ok()?,
            Pieces::parse(value).ok()?.to_numeric_offset()?,
        ),
    };
    Some(time.display_with_offset(offset).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_children_do_not_replace_the_article_title() {
        let xml = r#"<rss xmlns:media="http://search.yahoo.com/mrss/"><channel><item>
            <title>Article</title><link>https://news.example/a</link>
            <media:content url="https://news.example/a.jpg" medium="image"><media:title>Photo</media:title></media:content>
            </item><item><media:title>Photo</media:title><title>Second</title>
            <link>https://news.example/b</link></item></channel></rss>"#;
        let items = parse(xml, &Url::parse("https://news.example/rss").unwrap()).unwrap();
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["Article", "Second"]);
    }

    /// Video feeds have no other description.
    #[test]
    fn a_media_description_is_the_summary_when_there_is_no_other() {
        let xml = r#"<feed xmlns:media="http://search.yahoo.com/mrss/"><entry>
            <title>Video</title><link href="https://news.example/v"/>
            <media:group><media:title>Video</media:title><media:description>About it</media:description></media:group>
            </entry></feed>"#;
        let items = parse(xml, &Url::parse("https://news.example/rss").unwrap()).unwrap();
        assert_eq!(items[0].summary, "About it");
    }
}
