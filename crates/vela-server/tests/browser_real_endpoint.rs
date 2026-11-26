#[path = "browser_real/harness.rs"]
mod harness;

use std::{sync::atomic::Ordering, time::Duration};

use vela_server::{
    browser::{
        self, Browser, BrowserRole, BrowserRuntimeConfig, BrowserSession, ResourceKind,
        SessionRequest, WaitUntil,
    },
    config::{BrowserConfig, BrowserEndpointConfig},
};

fn crawl_request() -> SessionRequest {
    SessionRequest {
        role: BrowserRole::Crawl,
        cookies: Vec::new(),
        block_resources: vec![ResourceKind::Image],
        allowed_hosts: Vec::new(),
    }
}

#[tokio::test]
async fn real_browser_endpoint_contract() {
    let endpoint = match std::env::var("BROWSER_TEST_ENDPOINT") {
        Ok(endpoint) => endpoint,
        Err(std::env::VarError::NotPresent) => {
            println!("BROWSER_TEST_ENDPOINT is not set; real-browser checks were not run.");
            return;
        }
        Err(error) => panic!("could not read BROWSER_TEST_ENDPOINT: {error}"),
    };

    let server = harness::start_test_server().await;
    let proxy = harness::TcpProxy::start(&endpoint)
        .await
        .unwrap_or_else(|error| panic!("could not start browser test TCP proxy: {error}"));
    let browser_config = BrowserConfig {
        max_sessions: 1,
        acquire_timeout_secs: 1,
        crawl: Some(BrowserEndpointConfig {
            kind: "connect".into(),
            endpoint: proxy.endpoint(),
        }),
        ..BrowserConfig::default()
    };
    let runtime_config = BrowserRuntimeConfig::from_browser_config(&browser_config).unwrap();
    assert!(
        browser::init(runtime_config),
        "browser runtime should initialize once"
    );
    let browser = browser::shared();

    let first = browser.open_session(crawl_request()).await.unwrap();
    assert!(matches!(
        browser.open_session(crawl_request()).await,
        Err(vela_server::browser::BrowserError::Busy)
    ));

    let static_url = server.base_url.join("static").unwrap();
    let page = first
        .navigate(
            static_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, Some(200));
    assert_eq!(page.final_url, static_url.as_str());

    let javascript_url = server.base_url.join("javascript").unwrap();
    let page = first
        .navigate(
            javascript_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, Some(200));
    let rendered = first
        .evaluate_json("document.body.innerText", false, Duration::from_secs(5))
        .await
        .unwrap();
    assert!(
        rendered
            .as_str()
            .unwrap_or_default()
            .contains("javascript-ready")
    );

    let redirect_url = server.base_url.join("redirect").unwrap();
    let final_url = server.base_url.join("final").unwrap();
    let page = first
        .navigate(
            redirect_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, Some(200));
    assert_eq!(page.final_url, final_url.as_str());

    let missing_url = server.base_url.join("missing").unwrap();
    let page = first
        .navigate(
            missing_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, Some(404));

    let cookie_url = server.base_url.join("cookie").unwrap();
    first
        .navigate(
            cookie_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    let cookies = first.cookies(&[cookie_url.as_str()]).await.unwrap();
    assert!(cookies.iter().any(|cookie| cookie.name == "isolated"));

    let images_url = server.base_url.join("images").unwrap();
    first
        .navigate(
            images_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(server.image_requests.load(Ordering::SeqCst), 0);
    first.close().await;

    let second = browser.open_session(crawl_request()).await.unwrap();
    assert!(
        second
            .cookies(&[cookie_url.as_str()])
            .await
            .unwrap()
            .is_empty()
    );
    second.close().await;

    let disconnected = browser.open_session(crawl_request()).await.unwrap();
    proxy.cut().await;
    assert!(
        disconnected
            .evaluate_json("1 + 1", false, Duration::from_secs(5))
            .await
            .is_err(),
        "an active session should fail after its TCP proxy is cut"
    );
    drop(disconnected);
    proxy.restore().await;

    let recovered = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(session) = browser.open_session(crawl_request()).await {
                let static_url = server.base_url.join("static").unwrap();
                if session
                    .navigate(
                        static_url.as_str(),
                        WaitUntil::Load,
                        Duration::from_secs(10),
                    )
                    .await
                    .is_ok()
                {
                    break session;
                }
                drop(session);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("browser connection should recover after the TCP proxy is restored");
    recovered.close().await;
    proxy.stop().await;
    server.stop().await;
}
