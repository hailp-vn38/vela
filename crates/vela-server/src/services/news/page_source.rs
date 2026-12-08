use std::{net::IpAddr, sync::Arc, time::Duration};

use async_trait::async_trait;
use news::{LoadedPage, PageError, PageSource};
use tokio::{
    net::lookup_host,
    time::{Instant, timeout_at},
};
use url::{Host, Url};

use crate::browser::{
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
            return Err(PageError::Failed(reason));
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
        .map_err(|_| page_timeout())?
        .map_err(page_error)?;

        let result = timeout_at(deadline, async {
            session.limit_loading().await.map_err(page_error)?;
            let load = session
                .navigate(url.as_str(), WaitUntil::Load, remaining(deadline)?)
                .await
                .map_err(page_error)?;
            let final_url = parse_http_url(&load.final_url)?;
            ensure_public_address(&final_url).await?;

            let status = session.page_status().await.map_err(page_error)?;
            check_page_status(status, load)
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
    PageError::Failed("browser page operation timed out".into())
}

fn page_error(error: BrowserError) -> PageError {
    match error {
        BrowserError::HostNotAllowed(_) => PageError::Blocked,
        BrowserError::Unavailable(reason) if reason.contains("not supported") => {
            PageError::Unsupported
        }
        BrowserError::Busy => PageError::Failed("browser session capacity is busy".into()),
        BrowserError::Unavailable(reason) | BrowserError::Protocol(reason) => {
            PageError::Failed(reason)
        }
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
    if addresses.iter().any(is_blocked_address) {
        return Err(PageError::Blocked);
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
mod tests {
    use std::{sync::Arc, time::Duration};

    use news::{PageError, PageSource};

    use super::NewsPageSource;
    use crate::browser::{
        BrowserPageStatus, BrowserRole, PageLoad, ResourceKind, WaitUntil,
        testing::{FakeBrowser, FakeCall},
    };

    fn source(browser: &FakeBrowser) -> NewsPageSource {
        NewsPageSource::new(Arc::new(browser.clone()))
    }

    fn success() -> PageLoad {
        PageLoad {
            http_status: Some(200),
            final_url: "https://198.51.100.7/article".into(),
        }
    }

    #[tokio::test]
    async fn news_page_source_opens_a_cookie_free_news_session_and_returns_markdown() {
        let browser = FakeBrowser::new();
        browser.set_navigate_result(Ok(success()));
        browser.set_page_status_result(Ok(BrowserPageStatus {
            http_status: Some(200),
            ..BrowserPageStatus::default()
        }));
        browser.set_page_markdown_result(Ok(Some("Article body".into())));

        let page = source(&browser)
            .open("https://198.51.100.7/article")
            .await
            .unwrap();
        assert_eq!(
            page.markdown(Some("article"), 300_000).await.unwrap(),
            Some("Article body".into())
        );
        page.close().await;

        let calls = browser.calls();
        assert!(calls.contains(&FakeCall::OpenSession {
            role: BrowserRole::News,
            cookie_count: 0,
            block_resources: Vec::<ResourceKind>::new(),
            allowed_hosts: Vec::new(),
        }));
        assert!(calls.iter().any(|call| matches!(
            call,
            FakeCall::Navigate { url, wait, timeout }
                if url == "https://198.51.100.7/article"
                    && *wait == WaitUntil::Load
                    && *timeout <= Duration::from_secs(20)
                    && *timeout > Duration::from_secs(19)
        )));
        assert!(calls.contains(&FakeCall::LimitLoading));
        assert!(calls.contains(&FakeCall::PageStatus));
        assert!(calls.contains(&FakeCall::PageMarkdown {
            selector: Some("article".into()),
            max_bytes: 200_000,
        }));
        assert_eq!(calls.last(), Some(&FakeCall::Close));
    }

    #[tokio::test]
    async fn news_page_source_rejects_http_errors_and_bot_challenges() {
        for (page_status, expected) in [
            (
                BrowserPageStatus {
                    http_status: Some(403),
                    ..BrowserPageStatus::default()
                },
                PageError::Status(403),
            ),
            (
                BrowserPageStatus {
                    bot_challenge: Some("cloudflare".into()),
                    ..BrowserPageStatus::default()
                },
                PageError::Blocked,
            ),
        ] {
            let browser = FakeBrowser::new();
            browser.set_navigate_result(Ok(success()));
            browser.set_page_status_result(Ok(page_status));

            assert!(matches!(
                source(&browser).open("https://198.51.100.7/article").await,
                Err(error) if error == expected
            ));
            assert_eq!(browser.calls().last(), Some(&FakeCall::Close));
        }
    }

    #[tokio::test]
    async fn news_page_source_rejects_internal_final_urls_before_reading_page_status() {
        let browser = FakeBrowser::new();
        browser.set_navigate_result(Ok(PageLoad {
            http_status: Some(200),
            final_url: "http://127.0.0.1:8080/private".into(),
        }));

        assert!(matches!(
            source(&browser).open("https://198.51.100.7/article").await,
            Err(PageError::Blocked)
        ));
        let calls = browser.calls();
        assert!(!calls.contains(&FakeCall::PageStatus));
        assert_eq!(calls.last(), Some(&FakeCall::Close));
    }
}
