use serde::Deserialize;
use url::Url;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserConfig {
    #[serde(default = "default_max_sessions")]
    pub max_sessions: usize,
    #[serde(default = "default_acquire_timeout_secs")]
    pub acquire_timeout_secs: u64,
    #[serde(default)]
    pub crawl: Option<BrowserEndpointConfig>,
    #[serde(default)]
    pub trusted: Option<BrowserEndpointConfig>,
    #[serde(default)]
    pub site_auth: Option<BrowserEndpointConfig>,
    #[serde(default)]
    pub news: Option<BrowserEndpointConfig>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserEndpointConfig {
    pub kind: String,
    pub endpoint: String,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            max_sessions: default_max_sessions(),
            acquire_timeout_secs: default_acquire_timeout_secs(),
            crawl: None,
            trusted: None,
            site_auth: None,
            news: None,
        }
    }
}

fn default_max_sessions() -> usize {
    4
}

fn default_acquire_timeout_secs() -> u64 {
    10
}

impl BrowserConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.max_sessions == 0 {
            return Err("browser.max_sessions must be positive".into());
        }
        if self.acquire_timeout_secs == 0 {
            return Err("browser.acquire_timeout_secs must be positive".into());
        }

        let mut endpoints = Vec::new();
        for (role, endpoint) in [
            ("crawl", &self.crawl),
            ("trusted", &self.trusted),
            ("site_auth", &self.site_auth),
            ("news", &self.news),
        ] {
            let Some(endpoint) = endpoint else {
                continue;
            };
            if endpoint.kind != "connect" {
                return Err(format!("browser.{role}.kind must be connect"));
            }

            let url = Url::parse(&endpoint.endpoint)
                .map_err(|_| format!("browser.{role}.endpoint must be an absolute URL"))?;
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(format!("browser.{role}.endpoint is invalid"));
            }
            let key = (
                url.scheme().to_owned(),
                url.host_str().unwrap_or_default().to_ascii_lowercase(),
                url.port_or_known_default().unwrap_or_default(),
            );
            if let Some((other_role, _)) = endpoints.iter().find(|(_, other)| other == &key) {
                return Err(format!(
                    "browser.{other_role} and browser.{role} must use different endpoints"
                ));
            }
            endpoints.push((role, key));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
