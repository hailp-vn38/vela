use std::{net::IpAddr, time::Duration};

use thiserror::Error;
use tokio::time::{Instant, timeout_at};
use url::{Host, Url};

use super::{
    Browser, BrowserAvailability, BrowserError, BrowserRole, ResourceKind, SessionRequest,
    WaitUntil,
};

#[derive(Clone, Copy, Debug)]
pub struct CrawlLimits {
    pub timeout: Duration,
    pub max_html_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedPage {
    pub final_url: String,
    pub http_status: Option<u16>,
    pub html: String,
}

#[derive(Debug, Error)]
pub enum CrawlError {
    #[error("URL must be an absolute http(s) URL without userinfo")]
    InvalidUrl,
    #[error("crawl URL resolves to a blocked network address")]
    BlockedAddress,
    #[error("crawl host could not be resolved")]
    Dns,
    #[error("browser role Crawl is unavailable: {0}")]
    Unavailable(String),
    #[error("browser operation failed: {0}")]
    Browser(#[from] BrowserError),
    #[error("browser did not return HTML text")]
    InvalidHtml,
    #[error("rendered HTML exceeded the {limit}-byte limit")]
    HtmlTooLarge { limit: usize },
}

pub async fn fetch_rendered(
    browser: &dyn Browser,
    url: &str,
    limits: CrawlLimits,
) -> Result<RenderedPage, CrawlError> {
    let parsed = validate_url(url)?;
    let deadline = Instant::now() + limits.timeout;
    let session = timeout_at(deadline, async {
        resolve_and_check(&parsed).await?;
        if let BrowserAvailability::Unavailable { reason } =
            browser.availability(BrowserRole::Crawl)
        {
            return Err(CrawlError::Unavailable(reason));
        }
        browser
            .open_session(SessionRequest {
                role: BrowserRole::Crawl,
                cookies: Vec::new(),
                block_resources: vec![ResourceKind::Image, ResourceKind::Media, ResourceKind::Font],
                allowed_hosts: Vec::new(),
            })
            .await
            .map_err(CrawlError::from)
    })
    .await
    .map_err(|_| CrawlError::Browser(BrowserError::Timeout))??;

    let result = match timeout_at(deadline, async {
        let page = session
            .navigate(url, WaitUntil::Load, remaining(deadline)?)
            .await?;
        let final_url = validate_url(&page.final_url)?;
        resolve_and_check(&final_url).await?;

        let value = session
            .evaluate_json(
                "document.documentElement ? document.documentElement.outerHTML : null",
                true,
                remaining(deadline)?,
            )
            .await?;
        let html = value.as_str().ok_or(CrawlError::InvalidHtml)?;
        if html.len() > limits.max_html_bytes {
            return Err(CrawlError::HtmlTooLarge {
                limit: limits.max_html_bytes,
            });
        }

        Ok(RenderedPage {
            final_url: final_url.into(),
            http_status: page.http_status,
            html: html.to_owned(),
        })
    })
    .await
    {
        Ok(result) => result,
        Err(_) => Err(CrawlError::Browser(BrowserError::Timeout)),
    };

    session.close().await;
    result
}

fn remaining(deadline: Instant) -> Result<Duration, CrawlError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        Err(CrawlError::Browser(BrowserError::Timeout))
    } else {
        Ok(remaining)
    }
}

fn validate_url(value: &str) -> Result<Url, CrawlError> {
    let parsed = Url::parse(value).map_err(|_| CrawlError::InvalidUrl)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host().is_none()
        || parsed.username() != ""
        || parsed.password().is_some()
        || has_userinfo(value)
    {
        return Err(CrawlError::InvalidUrl);
    }
    Ok(parsed)
}

fn has_userinfo(value: &str) -> bool {
    value
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'))
}

async fn resolve_and_check(url: &Url) -> Result<(), CrawlError> {
    let host = url.host().ok_or(CrawlError::InvalidUrl)?;
    let addresses = match host {
        Host::Ipv4(address) => vec![IpAddr::V4(address)],
        Host::Ipv6(address) => vec![IpAddr::V6(address)],
        Host::Domain(domain) => tokio::net::lookup_host((
            domain,
            url.port_or_known_default().ok_or(CrawlError::InvalidUrl)?,
        ))
        .await
        .map_err(|_| CrawlError::Dns)?
        .map(|address| address.ip())
        .collect::<Vec<_>>(),
    };

    if addresses.is_empty() {
        return Err(CrawlError::Dns);
    }
    if addresses.iter().any(is_blocked_address) {
        return Err(CrawlError::BlockedAddress);
    }
    Ok(())
}

fn is_blocked_address(address: &IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_unspecified()
                || address.is_multicast()
        }
        IpAddr::V6(address) => {
            address
                .to_ipv4_mapped()
                .is_some_and(|mapped| is_blocked_address(&IpAddr::V4(mapped)))
                || address.is_unique_local()
                || address.is_loopback()
                || address.is_unicast_link_local()
                || address.is_unspecified()
                || address.is_multicast()
        }
    }
}

#[cfg(test)]
mod tests;
