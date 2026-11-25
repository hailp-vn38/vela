use std::sync::Arc;

use crate::browser::{Browser, testing::FakeBrowser};

use super::{SharedMusePool, WsNoiseVmTransport};

#[test]
fn muse_pool_new_with_options_accepts_an_injected_browser() {
    let browser: Arc<dyn Browser> = Arc::new(FakeBrowser::new());
    let pool = SharedMusePool::new_with_options(
        reqwest::Client::new(),
        Arc::new(WsNoiseVmTransport),
        false,
        Some(Arc::clone(&browser)),
        vec![],
        0,
        Arc::new(|_, _, _| Box::pin(async {})),
    );

    let injected = pool
        .inner
        .fallback_browser
        .as_ref()
        .expect("test browser is injected");
    assert!(Arc::ptr_eq(injected, &browser));
}
