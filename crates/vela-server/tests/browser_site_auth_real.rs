#[path = "browser_real/harness.rs"]
mod harness;

use std::time::Duration;

use vela_server::{
    browser::{
        self, Browser, BrowserError, BrowserRole, BrowserRuntimeConfig, ResourceKind,
        SessionRequest, WaitUntil,
    },
    config::{BrowserConfig, BrowserEndpointConfig},
};

#[tokio::test]
async fn real_browser_site_auth_blocks_external_host() {
    let endpoint = match std::env::var("BROWSER_TEST_ENDPOINT") {
        Ok(endpoint) => endpoint,
        Err(std::env::VarError::NotPresent) => {
            println!("BROWSER_TEST_ENDPOINT is not set; SiteAuth browser check was not run.");
            return;
        }
        Err(error) => panic!("could not read BROWSER_TEST_ENDPOINT: {error}"),
    };

    let server = harness::start_test_server().await;
    let browser_config = BrowserConfig {
        max_sessions: 1,
        acquire_timeout_secs: 1,
        site_auth: Some(BrowserEndpointConfig {
            kind: "connect".into(),
            endpoint,
        }),
        ..BrowserConfig::default()
    };
    let runtime_config = BrowserRuntimeConfig::from_browser_config(&browser_config).unwrap();
    assert!(
        browser::init(runtime_config),
        "browser runtime should initialize once"
    );
    let browser = browser::shared();
    let allowed_host = server.base_url.host_str().unwrap().to_owned();
    let request = SessionRequest {
        role: BrowserRole::SiteAuth,
        cookies: Vec::new(),
        block_resources: vec![ResourceKind::Image],
        allowed_hosts: vec![allowed_host],
    };

    let direct_navigation = browser.open_session(request.clone()).await.unwrap();
    assert!(matches!(
        direct_navigation
            .navigate(
                "https://outside.invalid/",
                WaitUntil::Load,
                Duration::from_secs(5),
            )
            .await,
        Err(BrowserError::HostNotAllowed(_))
    ));

    let session = browser.open_session(request).await.unwrap();
    let redirect_url = server.base_url.join("site-auth-redirect").unwrap();
    let first_load = session
        .navigate(
            redirect_url.as_str(),
            WaitUntil::Load,
            Duration::from_secs(20),
        )
        .await;
    let violation_seen = match first_load {
        Err(BrowserError::HostNotAllowed(_)) => true,
        Err(error) => panic!("allowed SiteAuth page failed unexpectedly: {error}"),
        Ok(_) => false,
    };
    if !violation_seen {
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match session
                    .evaluate_json("1 + 1", false, Duration::from_secs(2))
                    .await
                {
                    Err(BrowserError::HostNotAllowed(_)) => break true,
                    Ok(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                    Err(error) => panic!("SiteAuth session failed unexpectedly: {error}"),
                }
            }
        })
        .await;
        assert!(
            result.unwrap_or(false),
            "external page navigation was not rejected"
        );
    }

    session.close().await;
    server.stop().await;
}
