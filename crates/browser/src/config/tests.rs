use serde::Deserialize;

use super::BrowserConfig;

fn config(extra: &str) -> BrowserConfig {
    #[derive(Deserialize)]
    struct Wrapper {
        browser: BrowserConfig,
    }

    toml::from_str::<Wrapper>(&format!("[browser]\n{extra}"))
        .expect("browser config parses")
        .browser
}

#[test]
fn browser_config_defaults_capacity_and_timeout() {
    let config: BrowserConfig = toml::from_str("").expect("empty browser config parses");
    assert_eq!(config.max_sessions, 4);
    assert_eq!(config.acquire_timeout_secs, 10);
    assert!(config.crawl.is_none());
}

#[test]
fn browser_config_accepts_news_endpoint() {
    let config = config(
        "max_sessions = 4\n\
         [browser.news]\nkind = \"connect\"\nendpoint = \"http://127.0.0.1:9225\"",
    );

    assert!(config.validate().is_ok());
    assert_eq!(
        config
            .news
            .as_ref()
            .map(|endpoint| endpoint.endpoint.as_str()),
        Some("http://127.0.0.1:9225")
    );
}

#[test]
fn browser_config_rejects_duplicate_normalized_role_endpoints() {
    let config = config(
        "max_sessions = 2\n\
         [browser.crawl]\nkind = \"connect\"\nendpoint = \"http://LOCALHOST:80\"\n\
         [browser.news]\nkind = \"connect\"\nendpoint = \"http://localhost/other-path\"",
    );

    assert!(config.validate().is_err());
}

#[test]
fn browser_config_rejects_removed_trusted_role() {
    let parsed = toml::from_str::<BrowserConfig>(
        "[trusted]\nkind = \"connect\"\nendpoint = \"http://127.0.0.1:9224\"",
    );

    assert!(parsed.is_err());
}

#[test]
fn browser_config_rejects_non_connect_kind() {
    let config = config("[browser.crawl]\nkind = \"launch\"\nendpoint = \"http://localhost:9222\"");

    assert!(config.validate().is_err());
}

#[test]
fn browser_config_rejects_zero_acquire_timeout() {
    let config = config("acquire_timeout_secs = 0");

    assert!(config.validate().is_err());
}
