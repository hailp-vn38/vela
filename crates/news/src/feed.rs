use std::time::Duration;

use chrono::DateTime;
use quick_xml::{Reader, events::Event};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{NewsError, address};

const MAX_REDIRECTS: usize = 10;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedItem {
    pub url: String,
    pub title: String,
    pub summary: String,
    pub published_at: Option<String>,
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
            let body = response
                .text()
                .await
                .map_err(|_| NewsError::Feed("response body could not be read".into()))?;
            let mut items = parse(&body, &url)?;
            for item in &mut items {
                item.url = address::checked_http_url(&item.url, self.allow_private_hosts).await?;
            }
            return Ok(items);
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
                } else if current.is_some() && name == "link" {
                    if let Some(item) = &mut current {
                        if let Some(href) = element
                            .attributes()
                            .flatten()
                            .find(|attribute| attribute.key.local_name().as_ref() == b"href")
                            .and_then(|attribute| {
                                attribute
                                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    .ok()
                            })
                        {
                            item.link = href.into_owned();
                        }
                    }
                    field = Some(name);
                    text.clear();
                } else if current.is_some() && is_text_field(&name) {
                    field = Some(name);
                    text.clear();
                }
            }
            Ok(Event::Empty(element)) if current.is_some() => {
                if element.local_name().as_ref() == b"link" {
                    if let Some(item) = &mut current {
                        if let Some(href) = element
                            .attributes()
                            .flatten()
                            .find(|attribute| attribute.key.local_name().as_ref() == b"href")
                            .and_then(|attribute| {
                                attribute
                                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    .ok()
                            })
                        {
                            item.link = href.into_owned();
                        }
                    }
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
}

impl RawItem {
    fn set_field(&mut self, field: &str, value: &str) {
        match field {
            "title" => self.title = value.to_owned(),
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
    DateTime::parse_from_rfc3339(value)
        .or_else(|_| DateTime::parse_from_rfc2822(value))
        .ok()
        .map(|date| date.to_rfc3339())
}
