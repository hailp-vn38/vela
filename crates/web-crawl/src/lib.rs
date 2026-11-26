//! Bounded, scope-aware web crawling primitives.

mod frontier;
mod links;
mod politeness;
mod robots;
mod scope;

pub use scope::{Scope, ScopeRoot, UrlPattern, normalize_url};

use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrawlSpec {
    pub seeds: Vec<Url>,
    pub scope: Scope,
    pub max_pages: usize,
    pub max_depth: u32,
    pub min_host_delay: Duration,
    pub render: RenderPolicy,
    pub auth_check: AuthCheck,
    pub obey_robots: bool,
    pub content_selector: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthCheck {
    #[serde(default = "default_auth_status_codes")]
    pub status_codes: Vec<u16>,
    #[serde(default)]
    pub login_urls: Vec<UrlPattern>,
}

impl Default for AuthCheck {
    fn default() -> Self {
        Self {
            status_codes: default_auth_status_codes(),
            login_urls: Vec::new(),
        }
    }
}

fn default_auth_status_codes() -> Vec<u16> {
    vec![401, 403]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum RenderPolicy {
    Never,
    Always,
    WhenEmpty { min_text_chars: usize },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FetchRequest {
    pub url: Url,
    pub kind: FetchKind,
    pub validators: Option<Validators>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FetchKind {
    #[default]
    Page,
    Robots,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Validators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FetchedPage {
    NotModified {
        final_url: Url,
    },
    Body {
        final_url: Url,
        status: u16,
        html: String,
        validators: Validators,
    },
}

#[async_trait]
pub trait PageFetcher: Send + Sync {
    async fn fetch(&self, request: FetchRequest) -> Result<FetchedPage, FetchError>;

    /// User-agent sent for page requests; robots group selection uses the same identity.
    fn user_agent(&self) -> &str {
        "VelaCrawler/0.1.0"
    }
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum FetchError {
    #[error("blocked: {0}")]
    Blocked(String),
    #[error("request timed out")]
    Timeout,
    #[error("response exceeded the configured size limit")]
    TooLarge,
    #[error("network error: {0}")]
    Network(String),
    #[error("HTTP status {0}")]
    Http(u16),
    #[error("fetcher unavailable: {0}")]
    Unavailable(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KnownPages {
    pub links: std::collections::BTreeMap<String, Vec<Url>>,
}

#[derive(Clone, Debug, Default)]
pub struct CrawlReport {
    pub stop: StopReason,
    pub changed: Vec<CrawledPage>,
    pub unchanged: usize,
    pub failed: Vec<(Url, FetchError)>,
    pub known: KnownPages,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum StopReason {
    #[default]
    Completed,
    MaxPages,
    Cancelled,
    AuthRequired {
        at: Url,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrawledPage {
    pub url: Url,
    pub html: String,
    pub content_hash: [u8; 32],
}

pub async fn crawl(
    spec: &CrawlSpec,
    known: &KnownPages,
    http: &dyn PageFetcher,
    rendered: Option<&dyn PageFetcher>,
    cancel: CancellationToken,
) -> CrawlReport {
    frontier::crawl(spec, known, http, rendered, cancel).await
}
