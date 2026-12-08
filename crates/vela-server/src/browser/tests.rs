use std::{sync::Arc, time::Duration};

use serde_json::json;

use super::{
    Browser, BrowserAvailability, BrowserCookie, BrowserError, BrowserRole, BrowserRuntimeConfig,
    CookieParam, PageLoad, SameSite, SessionRequest, WaitUntil,
    runtime::{BrowserRuntime, BrowserRuntimeRegistry},
    testing::{FakeBrowser, FakeCall},
};
use crate::config::SecretString;

fn request(role: BrowserRole) -> SessionRequest {
    SessionRequest {
        role,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: Vec::new(),
    }
}

fn runtime(fake: &FakeBrowser, max_sessions: usize) -> BrowserRuntime {
    BrowserRuntime::new(
        BrowserRuntimeConfig::new(max_sessions, Duration::from_millis(10))
            .with_adapter(BrowserRole::Crawl, Arc::new(fake.clone())),
    )
}

fn site_auth_runtime(fake: &FakeBrowser) -> BrowserRuntime {
    BrowserRuntime::new(
        BrowserRuntimeConfig::new(2, Duration::from_millis(10))
            .with_adapter(BrowserRole::SiteAuth, Arc::new(fake.clone())),
    )
}

fn site_auth_request(allowed_hosts: &[&str]) -> SessionRequest {
    SessionRequest {
        role: BrowserRole::SiteAuth,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: allowed_hosts
            .iter()
            .map(|host| (*host).to_owned())
            .collect(),
    }
}

#[tokio::test]
async fn browser_runtime_limits_sessions_and_releases_capacity_on_close_and_drop() {
    let fake = FakeBrowser::new();
    let runtime = runtime(&fake, 1);

    let first = runtime
        .open_session(request(BrowserRole::Crawl))
        .await
        .unwrap();
    assert!(matches!(
        runtime.open_session(request(BrowserRole::Crawl)).await,
        Err(BrowserError::Busy)
    ));

    let ((), ()) = tokio::join!(first.close(), first.close());
    first.close().await;
    let second = runtime
        .open_session(request(BrowserRole::Crawl))
        .await
        .unwrap();
    drop(second);
    let third = runtime
        .open_session(request(BrowserRole::Crawl))
        .await
        .unwrap();
    third.close().await;

    let calls = fake.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|call| matches!(call, FakeCall::OpenSession { .. }))
            .count(),
        3
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| matches!(call, FakeCall::Close))
            .count(),
        2
    );
}

#[tokio::test]
async fn browser_unconfigured_role_is_unavailable() {
    let fake = FakeBrowser::new();
    let runtime = runtime(&fake, 1);

    assert!(matches!(
        runtime.availability(BrowserRole::Trusted),
        super::BrowserAvailability::Unavailable { .. }
    ));
    assert!(matches!(
        runtime.open_session(request(BrowserRole::Trusted)).await,
        Err(BrowserError::Unavailable(_))
    ));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn browser_fake_can_return_an_open_session_error() {
    let fake = FakeBrowser::new();
    fake.set_open_error(BrowserError::Protocol("scripted open failure".into()));
    let runtime = runtime(&fake, 1);

    assert!(matches!(
        runtime.open_session(request(BrowserRole::Crawl)).await,
        Err(BrowserError::Protocol(message)) if message == "scripted open failure"
    ));
    assert_eq!(
        fake.calls(),
        vec![FakeCall::OpenSession {
            role: BrowserRole::Crawl,
            cookie_count: 0,
            block_resources: Vec::new(),
            allowed_hosts: Vec::new(),
        }]
    );
}

#[tokio::test]
async fn browser_crawl_rejects_cookies_before_calling_adapter() {
    let fake = FakeBrowser::new();
    let runtime = runtime(&fake, 1);
    let mut request = request(BrowserRole::Crawl);
    request.cookies.push(CookieParam {
        name: "session".into(),
        value: "cookie-secret".into(),
        domain: "example.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    });

    assert!(matches!(
        runtime.open_session(request).await,
        Err(BrowserError::Protocol(_))
    ));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn browser_news_rejects_cookies_and_allowed_hosts_before_calling_adapter() {
    let fake = FakeBrowser::new();
    let runtime = BrowserRuntime::new(
        BrowserRuntimeConfig::new(1, Duration::from_millis(10))
            .with_adapter(BrowserRole::News, Arc::new(fake.clone())),
    );
    let mut request_with_cookie = request(BrowserRole::News);
    request_with_cookie.cookies.push(CookieParam {
        name: "session".into(),
        value: "cookie-secret".into(),
        domain: "example.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    });
    assert!(matches!(
        runtime.open_session(request_with_cookie).await,
        Err(BrowserError::Protocol(_))
    ));

    let mut request = request(BrowserRole::News);
    request.allowed_hosts.push("example.test".into());
    assert!(matches!(
        runtime.open_session(request).await,
        Err(BrowserError::Protocol(_))
    ));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn browser_runtime_site_auth_validates_allowed_hosts_by_role() {
    let fake = FakeBrowser::new();
    let runtime = site_auth_runtime(&fake);

    assert!(matches!(
        runtime.open_session(site_auth_request(&[])).await,
        Err(BrowserError::Protocol(_))
    ));
    let mut crawl = request(BrowserRole::Crawl);
    crawl.allowed_hosts.push("example.test".into());
    assert!(matches!(
        runtime.open_session(crawl).await,
        Err(BrowserError::Protocol(_))
    ));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn browser_runtime_site_auth_rejects_cookies_outside_allowed_hosts() {
    let fake = FakeBrowser::new();
    let runtime = site_auth_runtime(&fake);
    let mut request = site_auth_request(&["example.test"]);
    request.cookies.push(CookieParam {
        name: "session".into(),
        value: "outside-cookie-secret".into(),
        domain: ".other.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    });

    assert!(matches!(
        runtime.open_session(request).await,
        Err(BrowserError::Protocol(_))
    ));
    assert!(fake.calls().is_empty());

    let fake = FakeBrowser::new();
    let runtime = site_auth_runtime(&fake);
    let mut request = site_auth_request(&["example.test"]);
    request.cookies.push(CookieParam {
        name: "session".into(),
        value: "child-cookie-secret".into(),
        domain: "sub.example.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    });
    assert!(matches!(
        runtime.open_session(request).await,
        Err(BrowserError::Protocol(_))
    ));
    assert!(fake.calls().is_empty());

    let fake = FakeBrowser::new();
    let runtime = site_auth_runtime(&fake);
    let mut request = site_auth_request(&["shop.example.test"]);
    request.cookies.push(CookieParam {
        name: "session".into(),
        value: "parent-cookie-secret".into(),
        domain: ".example.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    });
    let session = runtime.open_session(request).await.unwrap();
    assert!(matches!(
        fake.calls().first(),
        Some(FakeCall::OpenSession {
            cookie_count: 1,
            ..
        })
    ));
    session.close().await;
}

#[tokio::test]
async fn browser_runtime_site_auth_blocks_direct_and_redirected_navigation() {
    let fake = FakeBrowser::new();
    let runtime = site_auth_runtime(&fake);
    let session = runtime
        .open_session(site_auth_request(&["example.test"]))
        .await
        .unwrap();

    assert!(matches!(
        session
            .navigate(
                "https://outside.test/",
                WaitUntil::Load,
                Duration::from_secs(1),
            )
            .await,
        Err(BrowserError::HostNotAllowed(_))
    ));
    assert_eq!(
        fake.calls(),
        vec![
            FakeCall::OpenSession {
                role: BrowserRole::SiteAuth,
                cookie_count: 0,
                block_resources: Vec::new(),
                allowed_hosts: vec!["example.test".into()],
            },
            FakeCall::Close
        ]
    );

    let fake = FakeBrowser::new();
    fake.set_navigate_result(Ok(PageLoad {
        http_status: Some(200),
        final_url: "https://outside.test/redirect".into(),
    }));
    let runtime = site_auth_runtime(&fake);
    let session = runtime
        .open_session(site_auth_request(&["example.test"]))
        .await
        .unwrap();

    assert!(matches!(
        session
            .navigate(
                "https://example.test/start",
                WaitUntil::Load,
                Duration::from_secs(1),
            )
            .await,
        Err(BrowserError::HostNotAllowed(_))
    ));
    assert!(matches!(fake.calls().last(), Some(FakeCall::Close)));
}

#[test]
fn browser_shared_registry_is_unavailable_before_init_and_ignores_later_init() {
    let registry = BrowserRuntimeRegistry::default();
    assert!(matches!(
        registry.shared().availability(BrowserRole::Crawl),
        super::BrowserAvailability::Unavailable { .. }
    ));

    assert!(registry.init(BrowserRuntimeConfig::default()));
    assert!(!registry.init(BrowserRuntimeConfig::default()));
    assert!(matches!(
        registry.shared().availability(BrowserRole::Trusted),
        super::BrowserAvailability::Unavailable { .. }
    ));
}

#[test]
fn browser_runtime_config_builds_adapters_for_configured_roles() {
    let config = crate::config::BrowserConfig {
        max_sessions: 2,
        acquire_timeout_secs: 3,
        crawl: Some(crate::config::BrowserEndpointConfig {
            kind: "connect".into(),
            endpoint: "http://localhost:9222".into(),
        }),
        trusted: None,
        site_auth: None,
        news: Some(crate::config::BrowserEndpointConfig {
            kind: "connect".into(),
            endpoint: "http://localhost:9225".into(),
        }),
    };
    let runtime = BrowserRuntime::new(BrowserRuntimeConfig::from_browser_config(&config).unwrap());

    assert_eq!(
        runtime.availability(BrowserRole::Crawl),
        BrowserAvailability::Available
    );
    assert_eq!(
        runtime.availability(BrowserRole::News),
        BrowserAvailability::Available
    );
    assert!(matches!(
        runtime.availability(BrowserRole::Trusted),
        BrowserAvailability::Unavailable { .. }
    ));
}

#[test]
fn browser_runtime_config_builds_site_auth_adapter() {
    let config = crate::config::BrowserConfig {
        max_sessions: 2,
        acquire_timeout_secs: 3,
        crawl: None,
        trusted: None,
        site_auth: Some(crate::config::BrowserEndpointConfig {
            kind: "connect".into(),
            endpoint: "http://localhost:9223".into(),
        }),
        news: None,
    };
    let runtime = BrowserRuntime::new(BrowserRuntimeConfig::from_browser_config(&config).unwrap());

    assert_eq!(
        runtime.availability(BrowserRole::SiteAuth),
        BrowserAvailability::Available
    );
}

#[test]
fn browser_cookie_debug_redacts_secret_values() {
    let cookie = CookieParam {
        name: "session".into(),
        value: "cookie-secret".into(),
        domain: "example.test".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    };
    let browser_cookie = BrowserCookie {
        name: "session".into(),
        value: SecretString::new("browser-cookie-secret"),
        domain: "example.test".into(),
        path: "/".into(),
        expires: None,
        secure: true,
        http_only: true,
        same_site: Some(SameSite::Lax),
    };

    let param_debug = format!("{cookie:?}");
    let cookie_debug = format!("{browser_cookie:?}");
    assert!(!param_debug.contains("cookie-secret"));
    assert!(param_debug.contains("[REDACTED]"));
    assert!(!cookie_debug.contains("browser-cookie-secret"));
    assert!(cookie_debug.contains("[REDACTED]"));
}

#[tokio::test]
async fn browser_fake_returns_scripted_results_and_records_interface_calls() {
    let fake = FakeBrowser::new();
    fake.set_navigate_result(Ok(PageLoad {
        http_status: Some(202),
        final_url: "https://example.test/final".into(),
    }));
    fake.set_evaluate_json_result(Err(BrowserError::JsException("script failed".into())));
    fake.set_cookies_result(Ok(vec![BrowserCookie {
        name: "session".into(),
        value: SecretString::new("returned-cookie-secret"),
        domain: "example.test".into(),
        path: "/".into(),
        expires: None,
        secure: true,
        http_only: true,
        same_site: None,
    }]));
    fake.set_call_function_result(Ok(json!("function-result-secret")));
    let runtime = runtime(&fake, 1);
    let session = runtime
        .open_session(request(BrowserRole::Crawl))
        .await
        .unwrap();

    let page = session
        .navigate(
            "https://example.test/start",
            WaitUntil::Load,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, Some(202));
    assert_eq!(page.final_url, "https://example.test/final");
    assert!(matches!(
        session
            .evaluate_json("window.value", true, Duration::from_secs(1))
            .await,
        Err(BrowserError::JsException(message)) if message == "script failed"
    ));
    let cookies = session.cookies(&["https://example.test"]).await.unwrap();
    assert_eq!(cookies[0].name, "session");
    let result = session
        .call_function(
            "(value) => value",
            vec![json!("argument-secret")],
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(result, json!("function-result-secret"));

    let calls = fake.calls();
    assert!(calls.contains(&FakeCall::Navigate {
        url: "https://example.test/start".into(),
        wait: WaitUntil::Load,
        timeout: Duration::from_secs(2),
    }));
    assert!(calls.contains(&FakeCall::EvaluateJson {
        expression: "window.value".into(),
        await_promise: true,
        timeout: Duration::from_secs(1),
    }));
    assert!(calls.contains(&FakeCall::Cookies {
        urls: vec!["https://example.test".into()],
    }));
    assert!(calls.contains(&FakeCall::CallFunction {
        function_declaration: "(value) => value".into(),
        argument_count: 1,
        timeout: Duration::from_secs(1),
    }));
    let debug = format!("{calls:?}");
    assert!(!debug.contains("argument-secret"));
    assert!(!debug.contains("function-result-secret"));

    session.close().await;
}
