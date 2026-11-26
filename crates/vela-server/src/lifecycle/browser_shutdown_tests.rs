use std::{sync::Arc, time::Duration};

use super::RuntimeLifecycle;
use crate::browser::{
    Browser, BrowserError, BrowserRole, BrowserRuntimeConfig, SessionRequest, local_runtime,
    testing::{FakeBrowser, FakeCall},
};

#[tokio::test]
async fn browser_shutdown_stops_acquisition_then_closes_tracked_sessions() {
    let fake = FakeBrowser::new();
    let config = BrowserRuntimeConfig::new(2, Duration::from_secs(1))
        .with_adapter(BrowserRole::Trusted, Arc::new(fake.clone()));
    let (browser, control) = local_runtime(config);
    let lifecycle = RuntimeLifecycle::new(Duration::from_secs(1));
    lifecycle.observe_browser_runtime(&control);
    let request = SessionRequest {
        role: BrowserRole::Trusted,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: Vec::new(),
    };
    let session = browser.open_session(request.clone()).await.unwrap();

    lifecycle.begin_shutdown();
    assert!(matches!(
        browser.open_session(request).await,
        Err(BrowserError::Unavailable(_))
    ));
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, FakeCall::Close)),
        "tracked browser sessions remain available while application sessions drain"
    );

    let application_session = lifecycle.drain().register();
    let owned = Arc::clone(&lifecycle);
    let shutdown = tokio::spawn(async move { owned.shutdown().await });
    tokio::task::yield_now().await;
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|call| matches!(call, FakeCall::Close))
            .count(),
        1,
        "browser contexts close before the remaining application drain"
    );
    drop(application_session);
    shutdown.await.unwrap();

    assert_eq!(
        fake.calls()
            .iter()
            .filter(|call| matches!(call, FakeCall::Close))
            .count(),
        1
    );
    session.close().await;
}
