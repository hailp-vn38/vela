use std::time::Duration;

use serde_json::json;

use super::{CrawlError, CrawlLimits, RenderedPage, fetch_rendered};
use crate::browser::{
    BrowserError, BrowserRole, PageLoad, ResourceKind,
    testing::{FakeBrowser, FakeCall},
};

fn limits(max_html_bytes: usize) -> CrawlLimits {
    CrawlLimits {
        timeout: Duration::from_secs(3),
        max_html_bytes,
    }
}

#[tokio::test]
async fn fetch_rendered_rejects_urls_with_unsupported_scheme_userinfo_or_blocked_ip() {
    let browser = FakeBrowser::new();

    for url in [
        "file:///etc/passwd",
        "https://user:password@8.8.8.8/",
        "http://127.0.0.1/",
        "http://[::ffff:127.0.0.1]/",
        "http://localhost/",
        "http://169.254.169.254/latest/meta-data/",
    ] {
        assert!(
            fetch_rendered(&browser, url, limits(1024)).await.is_err(),
            "{url}"
        );
    }

    assert!(browser.calls().is_empty());
}

#[tokio::test]
async fn fetch_rendered_closes_session_after_navigation_or_evaluation_error() {
    let browser = FakeBrowser::new();
    browser.set_navigate_result(Err(BrowserError::Timeout));

    assert!(
        fetch_rendered(&browser, "https://8.8.8.8/", limits(1024))
            .await
            .is_err()
    );
    assert!(matches!(browser.calls().last(), Some(FakeCall::Close)));

    let browser = FakeBrowser::new();
    browser.set_evaluate_json_result(Err(BrowserError::Timeout));
    assert!(
        fetch_rendered(&browser, "https://8.8.8.8/", limits(1024))
            .await
            .is_err()
    );
    assert!(matches!(browser.calls().last(), Some(FakeCall::Close)));
}

#[tokio::test]
async fn fetch_rendered_applies_one_deadline_and_closes_after_timeout() {
    let browser = FakeBrowser::new();
    browser.set_navigate_delay(Duration::from_millis(50));
    let limits = CrawlLimits {
        timeout: Duration::from_millis(5),
        max_html_bytes: 1024,
    };

    assert!(matches!(
        fetch_rendered(&browser, "https://8.8.8.8/", limits).await,
        Err(CrawlError::Browser(BrowserError::Timeout))
    ));
    let calls = browser.calls();
    assert!(matches!(calls.last(), Some(FakeCall::Close)));
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, FakeCall::EvaluateJson { .. }))
    );
}

#[tokio::test]
async fn fetch_rendered_limits_html_by_utf8_bytes_and_closes_session() {
    let browser = FakeBrowser::new();
    browser.set_evaluate_json_result(Ok(json!("€€")));

    assert!(matches!(
        fetch_rendered(&browser, "https://8.8.8.8/", limits(5)).await,
        Err(CrawlError::HtmlTooLarge { limit: 5 })
    ));
    assert!(matches!(browser.calls().last(), Some(FakeCall::Close)));
}

#[tokio::test]
async fn fetch_rendered_uses_crawl_role_and_resource_blocking() {
    let browser = FakeBrowser::new();
    browser.set_navigate_result(Ok(PageLoad {
        http_status: Some(201),
        final_url: "https://8.8.8.8/final".into(),
    }));
    browser.set_evaluate_json_result(Ok(json!("<html><body>ok</body></html>")));

    let page = fetch_rendered(&browser, "https://8.8.8.8/start", limits(128))
        .await
        .unwrap();
    assert_eq!(
        page,
        RenderedPage {
            final_url: "https://8.8.8.8/final".into(),
            http_status: Some(201),
            html: "<html><body>ok</body></html>".into(),
        }
    );
    assert!(matches!(
        browser.calls().first(),
        Some(FakeCall::OpenSession {
            role: BrowserRole::Crawl,
            cookie_count: 0,
            block_resources,
            ..
        }) if block_resources == &[
            ResourceKind::Image,
            ResourceKind::Media,
            ResourceKind::Font,
        ]
    ));
    assert!(matches!(browser.calls().last(), Some(FakeCall::Close)));
}
