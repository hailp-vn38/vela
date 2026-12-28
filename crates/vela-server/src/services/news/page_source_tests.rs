use std::{sync::Arc, time::Duration};

use news::{PageError, PageSource};

use super::NewsPageSource;
use browser::{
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

#[tokio::test]
async fn news_page_source_blames_the_browser_when_no_session_opens() {
    let browser = FakeBrowser::new();
    browser.set_open_error(browser::BrowserError::Protocol("context refused".into()));

    assert!(matches!(
        source(&browser).open("https://198.51.100.7/article").await,
        Err(PageError::Unavailable(_))
    ));
}
