use std::time::Duration;

use robotxt::{Agent, Robots};
use url::Url;

pub(crate) struct RobotsRules {
    parsed: Option<Robots>,
    crawl_delay: Duration,
}

impl RobotsRules {
    pub(crate) fn parse(body: &str, user_agent: &str) -> Self {
        let product_token = user_agent
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .split('/')
            .next()
            .unwrap_or_default();
        let parsed = Robots::parse(body.as_bytes(), Agent::Prefix(product_token));
        let crawl_delay = parsed.crawl_delay().unwrap_or_default();
        Self {
            parsed: Some(parsed),
            crawl_delay,
        }
    }

    pub(crate) fn allow_all() -> Self {
        Self {
            parsed: None,
            crawl_delay: Duration::ZERO,
        }
    }

    pub(crate) fn allows(&self, url: &Url) -> bool {
        self.parsed
            .as_ref()
            .is_none_or(|parsed| parsed.is_url_allowed(url))
    }

    pub(crate) fn crawl_delay(&self) -> Duration {
        self.crawl_delay
    }
}
