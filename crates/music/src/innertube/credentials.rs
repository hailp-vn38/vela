use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::header::SET_COOKIE;
use serde::{Deserialize, Serialize};

use super::api::Api;
use crate::CatalogError;

const FALLBACK_CLIENT_VERSION: &str = "1.20261006.10.00";
const HOME_TIMEOUT: Duration = Duration::from_secs(15);
const CREDENTIALS_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const HOME_RETRY_AFTER: Duration = Duration::from_secs(30);
const SHORT_PAGE_MAX_BYTES: usize = 32 * 1024;
const CONSENT_COOKIE: &str = "SOCS=CAISAiAD";

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct Credentials {
    pub(super) client_version: String,
    pub(super) visitor_data: String,
    pub(super) yec_cookie: Option<String>,
    fetched_at_unix_secs: u64,
}

#[derive(Default)]
pub(super) struct ApiState {
    credentials: Option<Credentials>,
    last_home_failure: Option<(Instant, CatalogError)>,
}

impl Api {
    pub(super) async fn credentials(&self, fresh: bool) -> Result<Credentials, CatalogError> {
        let mut state = self.state.lock().await;
        if !fresh {
            if let Some(credentials) = state
                .credentials
                .as_ref()
                .filter(|credentials| !expired(credentials))
            {
                return Ok(credentials.clone());
            }
            if let Some(credentials) = self.read_cache() {
                state.credentials = Some(credentials.clone());
                return Ok(credentials);
            }
        }
        if let Some((failed_at, error)) = &state.last_home_failure
            && failed_at.elapsed() < HOME_RETRY_AFTER
        {
            return Err(error.clone());
        }

        match self.fetch_credentials().await {
            Ok(credentials) => {
                state.credentials = Some(credentials.clone());
                state.last_home_failure = None;
                self.write_cache(&credentials);
                Ok(credentials)
            }
            Err(error) => {
                state.last_home_failure = Some((Instant::now(), error.clone()));
                Err(error)
            }
        }
    }

    async fn fetch_credentials(&self) -> Result<Credentials, CatalogError> {
        let response = self
            .http
            .get(format!("{}/", self.base_url.trim_end_matches('/')))
            .timeout(HOME_TIMEOUT)
            .header("Cookie", CONSENT_COOKIE)
            .header("User-Agent", super::USER_AGENT)
            .send()
            .await
            .map_err(|_| CatalogError::Offline)?;
        if !response.status().is_success() {
            return Err(CatalogError::Api(format!(
                "YouTube Music home returned HTTP {}",
                response.status()
            )));
        }

        let yec_cookie = response
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(|value| {
                let cookie = value.split(';').next()?;
                cookie
                    .starts_with("__Secure-YEC=")
                    .then(|| cookie.to_owned())
            });
        let html = response.text().await.map_err(|_| CatalogError::Offline)?;
        if html.len() <= SHORT_PAGE_MAX_BYTES && !html.contains("INNERTUBE_CONTEXT_GL") {
            return Err(CatalogError::Unavailable);
        }
        let visitor_data = extract_value(&html, "VISITOR_DATA")
            .ok_or_else(|| CatalogError::Api("YouTube Music visitor data was missing".into()))?;
        let client_version = extract_value(&html, "INNERTUBE_CLIENT_VERSION")
            .unwrap_or_else(|| FALLBACK_CLIENT_VERSION.to_owned());

        Ok(Credentials {
            client_version,
            visitor_data,
            yec_cookie,
            fetched_at_unix_secs: now_unix_secs(),
        })
    }

    fn read_cache(&self) -> Option<Credentials> {
        let bytes = std::fs::read(self.cache_path()).ok()?;
        let credentials: Credentials = serde_json::from_slice(&bytes).ok()?;
        (!expired(&credentials)).then_some(credentials)
    }

    fn write_cache(&self, credentials: &Credentials) {
        if std::fs::create_dir_all(&self.cache_dir).is_err() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec(credentials) else {
            return;
        };
        let _ = std::fs::write(self.cache_path(), bytes);
    }

    fn cache_path(&self) -> std::path::PathBuf {
        self.cache_dir.join("innertube.json")
    }
}

fn extract_value(html: &str, key: &str) -> Option<String> {
    let marker = format!("\"{key}\":\"");
    let value_start = html.find(&marker)? + marker.len();
    let remainder = &html[value_start..];
    let value_end = remainder.find('"')?;
    Some(remainder[..value_end].to_owned())
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn expired(credentials: &Credentials) -> bool {
    now_unix_secs().saturating_sub(credentials.fetched_at_unix_secs) >= CREDENTIALS_TTL.as_secs()
}
