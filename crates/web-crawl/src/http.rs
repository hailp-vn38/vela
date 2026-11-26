use std::{
    fmt,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

#[cfg(feature = "test-util")]
use std::collections::HashSet;

use async_trait::async_trait;
use futures_util::StreamExt;
use http::{HeaderName, HeaderValue, header};
use reqwest::{
    Client, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    redirect::Policy,
};
use tokio::net::lookup_host;
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::{FetchError, FetchKind, FetchRequest, FetchedPage, PageFetcher, Validators, markup};

#[derive(Clone)]
pub struct HttpAuth {
    pub hosts: Vec<String>,
    pub headers: Vec<(HeaderName, HeaderValue)>,
}

impl fmt::Debug for HttpAuth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpAuth")
            .field("hosts", &self.hosts)
            .field("headers", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone)]
pub struct HttpCookie {
    pub host: String,
    pub name: String,
    pub value: String,
    pub path: String,
    pub secure: bool,
}

impl fmt::Debug for HttpCookie {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpCookie")
            .field("host", &self.host)
            .field("name", &"[REDACTED]")
            .field("value", &"[REDACTED]")
            .field("path", &self.path)
            .field("secure", &self.secure)
            .finish()
    }
}

impl Drop for HttpCookie {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.name.zeroize();
        self.value.zeroize();
    }
}

#[derive(Clone)]
pub struct HttpFetcherConfig {
    pub timeout: Duration,
    pub max_html_bytes: usize,
    pub user_agent: String,
    pub max_redirects: u8,
    pub auth: Option<HttpAuth>,
}

impl fmt::Debug for HttpFetcherConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpFetcherConfig")
            .field("timeout", &self.timeout)
            .field("max_html_bytes", &self.max_html_bytes)
            .field("user_agent", &self.user_agent)
            .field("max_redirects", &self.max_redirects)
            .field("auth", &self.auth)
            .finish()
    }
}

pub struct HttpFetcher {
    config: HttpFetcherConfig,
    /// One pooled client per fetcher; its resolver re-checks every resolved address (S8).
    client: Result<Client, FetchError>,
    cookie_hosts: Vec<String>,
    cookies: Vec<HttpCookie>,
    ip_policy: IpPolicy,
}

/// Address policy shared by IP-literal checks and the DNS resolver.
#[derive(Clone, Default)]
struct IpPolicy {
    #[cfg(feature = "test-util")]
    test_allowlist: HashSet<IpAddr>,
}

impl IpPolicy {
    fn allows(&self, ip: IpAddr) -> bool {
        #[cfg(feature = "test-util")]
        if self.test_allowlist.contains(&ip) {
            return true;
        }
        !is_blocked_ip(ip)
    }
}

/// Resolves host names and drops private, loopback and link-local addresses before connecting.
struct GuardedResolver {
    policy: IpPolicy,
}

#[derive(Debug, thiserror::Error)]
#[error("host resolves only to a private or local address")]
struct BlockedAddress;

#[derive(Debug, thiserror::Error)]
#[error("DNS lookup failed")]
struct DnsFailed;

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy.clone();
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses = lookup_host((host.as_str(), 0))
                .await
                .map_err(|_| Box::new(DnsFailed) as Box<dyn std::error::Error + Send + Sync>)?
                .collect::<Vec<SocketAddr>>();
            if addresses.is_empty() {
                return Err(Box::new(DnsFailed) as Box<dyn std::error::Error + Send + Sync>);
            }
            let allowed = addresses
                .into_iter()
                .filter(|address| policy.allows(address.ip()))
                .collect::<Vec<_>>();
            if allowed.is_empty() {
                return Err(Box::new(BlockedAddress) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

fn build_client(config: &HttpFetcherConfig, policy: &IpPolicy) -> Result<Client, FetchError> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(config.timeout)
        .no_proxy()
        .dns_resolver(Arc::new(GuardedResolver {
            policy: policy.clone(),
        }))
        .build()
        .map_err(|_| FetchError::Network("HTTP client initialization failed".into()))
}

impl HttpFetcher {
    pub fn new(config: HttpFetcherConfig) -> Self {
        let mut config = config;
        if let Some(auth) = &mut config.auth {
            for (_, value) in &mut auth.headers {
                value.set_sensitive(true);
            }
        }

        let ip_policy = IpPolicy::default();
        Self {
            client: build_client(&config, &ip_policy),
            config,
            cookie_hosts: Vec::new(),
            cookies: Vec::new(),
            ip_policy,
        }
    }

    /// Adds host, path and secure-scoped cookies without exposing them in Debug output.
    pub fn with_cookies(mut self, allowed_hosts: Vec<String>, cookies: Vec<HttpCookie>) -> Self {
        self.cookie_hosts = allowed_hosts;
        self.cookies = cookies;
        self
    }

    /// Allows one explicit local address in tests while the production policy stays enabled.
    #[cfg(feature = "test-util")]
    pub fn allow_private_ip_for_tests(mut self, ip: IpAddr) -> Self {
        self.ip_policy.test_allowlist.insert(ip);
        self.client = build_client(&self.config, &self.ip_policy);
        self
    }

    /// Checks IP-literal hosts here; domain names are checked by `GuardedResolver`.
    fn check_host(&self, url: &Url) -> Result<String, FetchError> {
        let ip = match url.host() {
            Some(Host::Ipv4(ip)) => IpAddr::V4(ip),
            Some(Host::Ipv6(ip)) => IpAddr::V6(ip),
            Some(Host::Domain(host)) => return Ok(host.to_owned()),
            None => return Err(FetchError::Blocked("URL must have a host".into())),
        };
        if self.ip_policy.allows(ip) {
            Ok(url.host_str().unwrap_or_default().to_owned())
        } else {
            Err(FetchError::Blocked(
                "URL resolves to a private or local address".into(),
            ))
        }
    }

    async fn fetch_hop(
        &self,
        url: &Url,
        validators: Option<&Validators>,
        first_hop: bool,
    ) -> Result<reqwest::Response, FetchError> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(FetchError::Blocked(
                "only HTTP and HTTPS are allowed".into(),
            ));
        }
        if has_userinfo(url) {
            return Err(FetchError::Blocked(
                "URL user information is not allowed".into(),
            ));
        }

        let host = self.check_host(url)?;
        let client = self.client.as_ref().map_err(Clone::clone)?;

        let mut request = client
            .get(url.clone())
            .header(header::USER_AGENT, self.config.user_agent.as_str());
        if first_hop {
            if let Some(validators) = validators {
                if let Some(etag) = &validators.etag {
                    request = request.header(
                        header::IF_NONE_MATCH,
                        HeaderValue::from_str(etag)
                            .map_err(|_| FetchError::Blocked("invalid ETag validator".into()))?,
                    );
                }
                if let Some(last_modified) = &validators.last_modified {
                    request = request.header(
                        header::IF_MODIFIED_SINCE,
                        HeaderValue::from_str(last_modified).map_err(|_| {
                            FetchError::Blocked("invalid Last-Modified validator".into())
                        })?,
                    );
                }
            }
        }

        if let Some(auth) = &self.config.auth
            && auth.hosts.iter().any(|allowed| hosts_equal(allowed, &host))
        {
            for (name, value) in &auth.headers {
                request = request.header(name, value.clone());
            }
        }

        if self
            .cookie_hosts
            .iter()
            .any(|allowed| hosts_equal(allowed, &host))
        {
            let mut value = Zeroizing::new(String::new());
            for cookie in self.cookies.iter().filter(|cookie| {
                hosts_equal(&cookie.host, &host)
                    && (!cookie.secure || url.scheme() == "https")
                    && cookie_path_matches(url.path(), &cookie.path)
            }) {
                if !value.is_empty() {
                    value.push_str("; ");
                }
                value.push_str(&cookie.name);
                value.push('=');
                value.push_str(&cookie.value);
            }
            if !value.is_empty() {
                let mut value = HeaderValue::from_str(&value)
                    .map_err(|_| FetchError::Blocked("invalid cookie header".into()))?;
                value.set_sensitive(true);
                request = request.header(header::COOKIE, value);
            }
        }

        let response = request
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
        Ok(response)
    }
}

impl fmt::Debug for HttpFetcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpFetcher")
            .field("config", &self.config)
            .field("cookies", &"[REDACTED]")
            .finish()
    }
}

#[async_trait]
impl PageFetcher for HttpFetcher {
    async fn fetch(&self, request: FetchRequest) -> Result<FetchedPage, FetchError> {
        let mut current_url = request.url;
        for redirects in 0..=self.config.max_redirects {
            let response = self
                .fetch_hop(&current_url, request.validators.as_ref(), redirects == 0)
                .await?;
            let status = response.status();

            if status == StatusCode::NOT_MODIFIED {
                return Ok(FetchedPage::NotModified {
                    final_url: current_url,
                });
            }

            if is_redirect(status) {
                let Some(location) = response.headers().get(header::LOCATION) else {
                    return Err(FetchError::Http(status.as_u16()));
                };
                if redirects == self.config.max_redirects {
                    return Err(FetchError::Blocked("redirect limit exceeded".into()));
                }
                let location = location
                    .to_str()
                    .map_err(|_| FetchError::Blocked("invalid redirect location".into()))?;
                current_url = current_url
                    .join(location)
                    .map_err(|_| FetchError::Blocked("invalid redirect location".into()))?;
                continue;
            }

            if !status.is_success() {
                return Err(FetchError::Http(status.as_u16()));
            }
            validate_content_type(&response, request.kind)?;

            let response_validators = Validators {
                etag: response
                    .headers()
                    .get(header::ETAG)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned),
                last_modified: response
                    .headers()
                    .get(header::LAST_MODIFIED)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned),
            };
            let final_url = current_url;
            let mut stream = response.bytes_stream();
            let mut body = Vec::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|error| map_reqwest_error(&error))?;
                if body.len().saturating_add(chunk.len()) > self.config.max_html_bytes {
                    return Err(FetchError::TooLarge);
                }
                body.extend_from_slice(&chunk);
            }
            let html = String::from_utf8_lossy(&body).into_owned();
            if request.kind == FetchKind::Page
                && markup::exceeds_nesting_limit(&html, markup::MAX_NESTING_DEPTH)
            {
                return Err(markup::too_deep_error());
            }

            return Ok(FetchedPage::Body {
                final_url,
                status: status.as_u16(),
                html,
                validators: response_validators,
            });
        }

        Err(FetchError::Blocked("redirect limit exceeded".into()))
    }

    fn user_agent(&self) -> &str {
        &self.config.user_agent
    }
}

fn hosts_equal(left: &str, right: &str) -> bool {
    left.trim_end_matches('.')
        .eq_ignore_ascii_case(right.trim_end_matches('.'))
}

fn cookie_path_matches(request_path: &str, cookie_path: &str) -> bool {
    request_path == cookie_path
        || request_path
            .strip_prefix(cookie_path)
            .is_some_and(|suffix| cookie_path.ends_with('/') || suffix.starts_with('/'))
}

fn has_userinfo(url: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return true;
    }

    url.as_str()
        .split_once("://")
        .and_then(|(_, authority_and_path)| {
            authority_and_path
                .split(['/', '?', '#'])
                .next()
                .map(|authority| authority.contains('@'))
        })
        .unwrap_or(false)
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn validate_content_type(response: &reqwest::Response, kind: FetchKind) -> Result<(), FetchError> {
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let allowed = match kind {
        FetchKind::Page => matches!(content_type.as_str(), "text/html" | "application/xhtml+xml"),
        FetchKind::Robots => content_type == "text/plain",
    };
    if allowed {
        Ok(())
    } else {
        Err(FetchError::Blocked(
            "response content type is not allowed".into(),
        ))
    }
}

fn map_reqwest_error(error: &reqwest::Error) -> FetchError {
    if error.is_timeout() {
        return FetchError::Timeout;
    }
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        if cause.is::<BlockedAddress>() {
            return FetchError::Blocked(BlockedAddress.to_string());
        }
        if cause.is::<DnsFailed>() {
            return FetchError::Network(DnsFailed.to_string());
        }
        source = cause.source();
    }
    FetchError::Network("HTTP request failed".into())
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()
        }
        IpAddr::V6(ip) => {
            if ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
            {
                return true;
            }
            if let Some(ipv4) = ip.to_ipv4() {
                return ipv4.is_private()
                    || ipv4.is_loopback()
                    || ipv4.is_link_local()
                    || ipv4.is_unspecified();
            }
            false
        }
    }
}
