use std::{collections::HashMap, time::Duration};

use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Default)]
pub(crate) struct Politeness {
    last_request_by_host: HashMap<String, Instant>,
}

impl Politeness {
    pub(crate) async fn wait_for_request(
        &mut self,
        url: &Url,
        min_host_delay: Duration,
        crawl_delay: Duration,
        cancel: &CancellationToken,
    ) -> bool {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let delay = min_host_delay.max(crawl_delay);

        if let Some(last_request) = self.last_request_by_host.get(&host).copied() {
            let elapsed = Instant::now().saturating_duration_since(last_request);
            let mut remaining = delay.saturating_sub(elapsed);
            while !remaining.is_zero() {
                let interval = remaining.min(Duration::from_secs(3_600));
                tokio::select! {
                    _ = cancel.cancelled() => return false,
                    _ = sleep(interval) => {}
                }
                remaining = remaining.saturating_sub(interval);
            }
        }

        if cancel.is_cancelled() {
            return false;
        }

        self.last_request_by_host.insert(host, Instant::now());
        true
    }
}
