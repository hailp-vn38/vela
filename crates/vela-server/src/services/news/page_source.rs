use std::{net::IpAddr, sync::Arc, time::Duration};

use async_trait::async_trait;
use news::{LoadedPage, PageError, PageSource};
use tokio::{
    net::lookup_host,
    time::{Instant, timeout_at},
};
use url::{Host, Url};

use browser::{
    Browser, BrowserAvailability, BrowserError, BrowserPageStatus, BrowserRole, BrowserSession,
    PageLoad, SessionRequest, WaitUntil,
};

const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_MARKDOWN_BYTES: u32 = 200_000;

pub(crate) struct NewsPageSource {
    browser: Arc<dyn Browser>,
}

impl NewsPageSource {
    pub(crate) fn new(browser: Arc<dyn Browser>) -> Self {
        Self { browser }
    }
}

/// Lazy-loaded images keep a placeholder (often a 1x1 `data:` GIF) in `src` and the
/// real URL in a `data-*` attribute; copy the real URL into `src` before dumping Markdown.
const RESOLVE_LAZY_IMAGES: &str = r#"(() => {
  const pick = (el) => {
    for (const name of ['data-src', 'data-original', 'data-lazy-src', 'data-url']) {
      const value = el.getAttribute(name);
      if (value && !value.startsWith('data:')) return value;
    }
    const set = el.getAttribute('data-srcset') || el.getAttribute('srcset')
      || el.closest('picture')?.querySelector('source[data-srcset],source[srcset]')
        ?.getAttribute('data-srcset')
      || el.closest('picture')?.querySelector('source[srcset]')?.getAttribute('srcset');
    const first = set && set.split(',').pop().trim().split(/\s+/)[0];
    return first && !first.startsWith('data:') ? first : null;
  };
  let fixed = 0;
  for (const img of document.querySelectorAll('img')) {
    const src = img.getAttribute('src') || '';
    if (src && !src.startsWith('data:')) continue;
    const real = pick(img);
    if (!real) continue;
    try { img.setAttribute('src', new URL(real, document.baseURI).href); fixed++; } catch (_) {}
  }
  return fixed;
})()"#;

#[async_trait]
impl PageSource for NewsPageSource {
    async fn open(&self, value: &str) -> Result<Box<dyn LoadedPage>, PageError> {
        let deadline = Instant::now() + PAGE_TIMEOUT;
        let url = parse_http_url(value)?;
        timeout_at(deadline, ensure_public_address(&url))
            .await
            .map_err(|_| page_timeout())??;

        if let BrowserAvailability::Unavailable { reason } =
            self.browser.availability(BrowserRole::News)
        {
            return Err(PageError::Unavailable(reason));
        }
        let session = timeout_at(
            deadline,
            self.browser.open_session(SessionRequest {
                role: BrowserRole::News,
                cookies: Vec::new(),
                block_resources: Vec::new(),
                allowed_hosts: Vec::new(),
            }),
        )
        .await
        .map_err(|_| BrowserError::Timeout)
        .and_then(|session| session)
        // No page was requested yet, so the browser is at fault, not the article.
        .map_err(|error| PageError::Unavailable(error.to_string()))?;

        let result = timeout_at(deadline, async {
            session.limit_loading().await.map_err(page_error)?;
            let load = session
                .navigate(url.as_str(), WaitUntil::Load, remaining(deadline)?)
                .await
                .map_err(page_error)?;
            let final_url = parse_http_url(&load.final_url)?;
            ensure_public_address(&final_url).await?;

            let status = session.page_status().await.map_err(page_error)?;
            check_page_status(status, load)?;
            // Best effort: a page whose script fails still yields its text.
            let _ = session
                .evaluate_json(RESOLVE_LAZY_IMAGES, false, remaining(deadline)?)
                .await;
            Ok(())
        })
        .await
        .map_err(|_| page_timeout())
        .and_then(|result| result);

        match result {
            Ok(()) => Ok(Box::new(NewsLoadedPage { session })),
            Err(error) => {
                session.close().await;
                Err(error)
            }
        }
    }
}

struct NewsLoadedPage {
    session: Arc<dyn BrowserSession>,
}

#[async_trait]
impl LoadedPage for NewsLoadedPage {
    async fn markdown(
        &self,
        selector: Option<&str>,
        max_bytes: u32,
    ) -> Result<Option<String>, PageError> {
        self.session
            .page_markdown(selector, max_bytes.min(MAX_MARKDOWN_BYTES))
            .await
            .map_err(page_error)
    }

    async fn close(self: Box<Self>) {
        self.session.close().await;
    }
}

fn check_page_status(status: BrowserPageStatus, load: PageLoad) -> Result<(), PageError> {
    if let Some(status) = status.http_status.or(load.http_status)
        && !(200..300).contains(&status)
    {
        return Err(PageError::Status(status));
    }
    if status.bot_challenge.is_some() || status.navigate_error.is_some() {
        return Err(PageError::Blocked);
    }
    Ok(())
}

fn remaining(deadline: Instant) -> Result<Duration, PageError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        Err(page_timeout())
    } else {
        Ok(remaining)
    }
}

fn page_timeout() -> PageError {
    PageError::Timeout
}

fn page_error(error: BrowserError) -> PageError {
    match error {
        BrowserError::HostNotAllowed(_) => PageError::Blocked,
        BrowserError::Unavailable(reason) if reason.contains("not supported") => {
            PageError::Unsupported
        }
        BrowserError::Busy => PageError::Unavailable("browser session capacity is busy".into()),
        BrowserError::Unavailable(reason) => PageError::Unavailable(reason),
        BrowserError::Protocol(reason) => PageError::Failed(reason),
        BrowserError::Crashed => PageError::Failed("browser process crashed".into()),
        BrowserError::JsException(_) => PageError::Failed("browser JavaScript failed".into()),
        BrowserError::Timeout => page_timeout(),
    }
}

fn parse_http_url(value: &str) -> Result<Url, PageError> {
    let url = Url::parse(value).map_err(|_| PageError::Blocked)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(PageError::Blocked);
    }
    Ok(url)
}

async fn ensure_public_address(url: &Url) -> Result<(), PageError> {
    let addresses = match url.host().ok_or(PageError::Blocked)? {
        Host::Ipv4(address) => vec![IpAddr::V4(address)],
        Host::Ipv6(address) => vec![IpAddr::V6(address)],
        Host::Domain(domain) => lookup_host((
            domain,
            url.port_or_known_default().ok_or(PageError::Blocked)?,
        ))
        .await
        .map_err(|_| PageError::Failed("page host could not be resolved".into()))?
        .map(|address| address.ip())
        .collect(),
    };
    if addresses.is_empty() {
        return Err(PageError::Failed("page host could not be resolved".into()));
    }
    if addresses
        .iter()
        .any(|address| web_crawl::is_blocked_ip(*address))
    {
        return Err(PageError::Blocked);
    }
    Ok(())
}

#[cfg(test)]
#[path = "page_source_tests.rs"]
mod tests;
