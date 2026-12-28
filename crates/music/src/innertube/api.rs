use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::StatusCode;
use serde_json::{Value, json};

use super::{MUSIC_URL, credentials::Credentials};
use crate::CatalogError;

const CLIENT_NAME: &str = "WEB_REMIX";
const CLIENT_NAME_ID: &str = "67";
const CONSENT_COOKIE: &str = "SOCS=CAISAiAD";
const API_TIMEOUT: Duration = Duration::from_secs(15);
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_millis(1_500),
    Duration::from_secs(3),
];
const MAX_RETRIES: usize = RETRY_DELAYS.len();
const DEFAULT_HL: &str = "vi";
const DEFAULT_GL: &str = "VN";
const TIME_ZONE: &str = "Asia/Ho_Chi_Minh";
const UTC_OFFSET_MINUTES: i64 = 420;

pub(crate) struct Api {
    pub(super) http: reqwest::Client,
    pub(super) cache_dir: PathBuf,
    pub(super) base_url: String,
    pub(super) state: tokio::sync::Mutex<super::credentials::ApiState>,
}

impl Api {
    pub(crate) fn new(http: reqwest::Client, cache_dir: PathBuf) -> Self {
        Self::with_url(http, cache_dir, MUSIC_URL.to_owned())
    }

    #[cfg(feature = "player")]
    pub(crate) fn http_client(&self) -> reqwest::Client {
        self.http.clone()
    }

    #[cfg(test)]
    pub(crate) fn with_base_url(
        http: reqwest::Client,
        cache_dir: PathBuf,
        base_url: String,
    ) -> Self {
        Self::with_url(http, cache_dir, base_url)
    }

    fn with_url(http: reqwest::Client, cache_dir: PathBuf, base_url: String) -> Self {
        Self {
            http,
            cache_dir,
            base_url,
            state: tokio::sync::Mutex::new(super::credentials::ApiState::default()),
        }
    }

    #[cfg(feature = "player")]
    pub(crate) async fn visitor_data(&self, fresh: bool) -> Result<String, CatalogError> {
        Ok(self.credentials(fresh).await?.visitor_data)
    }

    pub(crate) async fn post(
        &self,
        endpoint: &str,
        body: Value,
        hl: Option<&str>,
    ) -> Result<Value, CatalogError> {
        let endpoint = format!(
            "{}/youtubei/v1/{endpoint}?prettyPrint=false",
            self.base_url.trim_end_matches('/')
        );

        #[allow(clippy::needless_range_loop)] // the last attempt has no delay
        for attempt in 0..=MAX_RETRIES {
            let credentials = self.credentials(false).await?;
            let request_body = request_body(body.clone(), &credentials, hl);
            let cookie = credentials
                .yec_cookie
                .as_deref()
                .map(|yec| format!("{CONSENT_COOKIE}; {yec}"))
                .unwrap_or_else(|| CONSENT_COOKIE.to_owned());
            let response = self
                .http
                .post(&endpoint)
                .timeout(API_TIMEOUT)
                .header("X-YouTube-Client-Name", CLIENT_NAME_ID)
                .header("X-YouTube-Client-Version", &credentials.client_version)
                .header("X-Goog-Visitor-Id", &credentials.visitor_data)
                .header("User-Agent", super::USER_AGENT)
                .header("Origin", MUSIC_URL)
                .header("Referer", format!("{MUSIC_URL}/"))
                .header("Cookie", cookie)
                .json(&request_body)
                .send()
                .await;

            match response {
                Ok(response) if response.status().is_success() => {
                    return response
                        .json::<Value>()
                        .await
                        .map_err(|error| CatalogError::Api(error.to_string()));
                }
                Ok(response) => {
                    let status = response.status();
                    let error = CatalogError::Api(format!("InnerTube returned HTTP {status}"));
                    let retry = retryable(status) || status == StatusCode::BAD_REQUEST;
                    if status == StatusCode::BAD_REQUEST {
                        self.credentials(true).await?;
                    }
                    if !retry {
                        return Err(error);
                    }
                    if attempt == MAX_RETRIES {
                        if status != StatusCode::BAD_REQUEST {
                            let _ = self.credentials(true).await;
                        }
                        return Err(error);
                    }
                    if status != StatusCode::BAD_REQUEST {
                        tokio::time::sleep(RETRY_DELAYS[attempt] + jitter(attempt)).await;
                    }
                }
                Err(_) => {
                    if attempt == MAX_RETRIES {
                        let _ = self.credentials(true).await;
                        return Err(CatalogError::Offline);
                    }
                    tokio::time::sleep(RETRY_DELAYS[attempt] + jitter(attempt)).await;
                }
            }
        }

        unreachable!("the retry loop returns a result")
    }
}

fn request_body(mut body: Value, credentials: &Credentials, hl: Option<&str>) -> Value {
    if !body.is_object() {
        body = json!({});
    }
    let root = body.as_object_mut().unwrap();
    let context = root.entry("context").or_insert_with(|| json!({}));
    if !context.is_object() {
        *context = json!({});
    }
    let context = context.as_object_mut().unwrap();
    let client = context.entry("client").or_insert_with(|| json!({}));
    if !client.is_object() {
        *client = json!({});
    }
    let client = client.as_object_mut().unwrap();
    client.extend(
        json!({
            "clientName": CLIENT_NAME,
            "clientVersion": credentials.client_version,
            "visitorData": credentials.visitor_data,
            "hl": hl.unwrap_or(DEFAULT_HL),
            "gl": DEFAULT_GL,
            "timeZone": TIME_ZONE,
            "utcOffsetMinutes": UTC_OFFSET_MINUTES
        })
        .as_object()
        .unwrap()
        .clone(),
    );
    body
}

fn retryable(status: StatusCode) -> bool {
    status == StatusCode::FORBIDDEN
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

fn jitter(attempt: usize) -> Duration {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    Duration::from_millis(u64::from(nanos % 250) + attempt as u64 % 7)
}

#[cfg(test)]
#[path = "api_tests/mod.rs"]
mod tests;
