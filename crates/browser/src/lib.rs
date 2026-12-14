mod cdp;
mod config;
mod connected;
pub mod crawl;
mod policy;
mod runtime;
mod session;

use std::{sync::Arc, time::Duration};

use serde_json::Value;

pub(crate) use cdp::{CdpConnection, CdpError, CdpEvent, CdpEventReceiver};
pub(crate) use connected::{BrowserCapabilities, ConnectedBrowser};

pub use config::{BrowserConfig, BrowserEndpointConfig};
pub use runtime::{BrowserRuntimeConfig, BrowserRuntimeControl};

/// A secret string that never shows its value in `Debug` output.
#[derive(Clone, Default)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

/// An isolated policy boundary for browser sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserRole {
    Crawl,
    Trusted,
    SiteAuth,
    News,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserAvailability {
    Available,
    Unavailable { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Image,
    Media,
    Font,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitUntil {
    Committed,
    DomContentLoaded,
    Load,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageLoad {
    pub http_status: Option<u16>,
    pub final_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserPageStatus {
    pub http_status: Option<u16>,
    pub bot_challenge: Option<String>,
    pub navigate_error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SessionRequest {
    pub role: BrowserRole,
    pub cookies: Vec<CookieParam>,
    pub block_resources: Vec<ResourceKind>,
    pub allowed_hosts: Vec<String>,
}

#[derive(Clone, PartialEq)]
pub struct CookieParam {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub expires: f64,
}

impl std::fmt::Debug for CookieParam {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CookieParam")
            .field("name", &self.name)
            .field("value", &"[REDACTED]")
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("secure", &self.secure)
            .field("expires", &self.expires)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    Strict,
    Lax,
    None,
}

#[derive(Clone, Debug)]
pub struct BrowserCookie {
    pub name: String,
    pub value: SecretString,
    pub domain: String,
    pub path: String,
    pub expires: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<SameSite>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BrowserError {
    #[error("browser unavailable: {0}")]
    Unavailable(String),
    #[error("browser session capacity is busy")]
    Busy,
    #[error("browser process crashed")]
    Crashed,
    #[error("browser protocol error: {0}")]
    Protocol(String),
    #[error("javascript execution failed")]
    JsException(String),
    #[error("browser operation timed out")]
    Timeout,
    #[error("browser host is not allowed: {0}")]
    HostNotAllowed(String),
}

#[async_trait::async_trait]
pub trait Browser: Send + Sync {
    fn availability(&self, role: BrowserRole) -> BrowserAvailability;

    async fn open_session(
        &self,
        request: SessionRequest,
    ) -> Result<Arc<dyn BrowserSession>, BrowserError>;
}

#[async_trait::async_trait]
pub trait BrowserSession: Send + Sync {
    async fn navigate(
        &self,
        url: &str,
        wait: WaitUntil,
        timeout: Duration,
    ) -> Result<PageLoad, BrowserError>;

    async fn evaluate_json(
        &self,
        expression: &str,
        await_promise: bool,
        timeout: Duration,
    ) -> Result<Value, BrowserError>;

    async fn call_function(
        &self,
        function_declaration: &str,
        args: Vec<Value>,
        timeout: Duration,
    ) -> Result<Value, BrowserError>;

    async fn cookies(&self, urls: &[&str]) -> Result<Vec<BrowserCookie>, BrowserError>;

    async fn page_markdown(
        &self,
        _selector: Option<&str>,
        _max_bytes: u32,
    ) -> Result<Option<String>, BrowserError> {
        Err(BrowserError::Unavailable(
            "LP page markdown is not supported by this browser".into(),
        ))
    }

    async fn page_status(&self) -> Result<BrowserPageStatus, BrowserError> {
        Err(BrowserError::Unavailable(
            "LP page status is not supported by this browser".into(),
        ))
    }

    async fn limit_loading(&self) -> Result<(), BrowserError> {
        Err(BrowserError::Unavailable(
            "LP loading controls are not supported by this browser".into(),
        ))
    }

    async fn close(&self);
}

/// Installs the process-wide runtime. The first call wins; later calls are ignored.
pub fn init(config: BrowserRuntimeConfig) -> bool {
    runtime::init(config)
}

/// Returns the process runtime, or an unavailable runtime before initialization.
pub fn shared() -> Arc<dyn Browser> {
    runtime::shared()
}

pub fn init_with_control(config: BrowserRuntimeConfig) -> BrowserRuntimeControl {
    runtime::init_with_control(config)
}

#[cfg(any(test, feature = "test-support"))]
pub fn local_runtime(config: BrowserRuntimeConfig) -> (Arc<dyn Browser>, BrowserRuntimeControl) {
    runtime::local_runtime(config)
}

#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
