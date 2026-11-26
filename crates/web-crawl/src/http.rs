use std::{
    fmt,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

#[cfg(feature = "test-util")]
use std::collections::HashSet;

use async_trait::async_trait;
use futures_util::StreamExt;
use http::{HeaderName, HeaderValue, header};
use reqwest::{Client, StatusCode, redirect::Policy};
use tokio::{net::lookup_host, time::timeout};
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::{FetchError, FetchKind, FetchRequest, FetchedPage, PageFetcher, Validators};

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
    cookie_hosts: Vec<String>,
    cookies: Vec<HttpCookie>,
    #[cfg(feature = "test-util")]
    test_private_ip_allowlist: HashSet<IpAddr>,
}

impl HttpFetcher {
    pub fn new(config: HttpFetcherConfig) -> Self {
        let mut config = config;
        if let Some(auth) = &mut config.auth {
            for (_, value) in &mut auth.headers {
                value.set_sensitive(true);
            }
        }

        Self {
            config,
            cookie_hosts: Vec::new(),
            cookies: Vec::new(),
            #[cfg(feature = "test-util")]
            test_private_ip_allowlist: HashSet::new(),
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
        self.test_private_ip_allowlist.insert(ip);
        self
    }

    async fn connect_ip(&self, url: &Url) -> Result<(String, SocketAddr, bool), FetchError> {
        let host = url
            .host_str()
            .ok_or_else(|| FetchError::Blocked("URL must have a host".into()))?;
        let port = url
            .port_or_known_default()
            .ok_or_else(|| FetchError::Blocked("URL must use HTTP or HTTPS".into()))?;

        match url.host() {
            Some(Host::Ipv4(ip)) => {
                self.check_ip(IpAddr::V4(ip))?;
                return Ok((host.to_owned(), SocketAddr::new(IpAddr::V4(ip), port), true));
            }
            Some(Host::Ipv6(ip)) => {
                self.check_ip(IpAddr::V6(ip))?;
                return Ok((host.to_owned(), SocketAddr::new(IpAddr::V6(ip), port), true));
            }
            Some(Host::Domain(_)) => {}
            None => return Err(FetchError::Blocked("URL must have a host".into())),
        }

        let addresses = timeout(self.config.timeout, lookup_host((host, port)))
            .await
            .map_err(|_| FetchError::Timeout)?
            .map_err(|_| FetchError::Network("DNS lookup failed".into()))?
            .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err(FetchError::Network(
                "DNS lookup returned no addresses".into(),
            ));
        }

        let mut selected = None;
        for address in addresses {
            if self.ip_allowed(address.ip()) {
                selected = Some(address);
                break;
            }
        }
        let address = selected.ok_or_else(|| {
            FetchError::Blocked("host resolves only to a private or local address".into())
        })?;
        Ok((host.to_owned(), address, false))
    }

    fn ip_allowed(&self, ip: IpAddr) -> bool {
        #[cfg(feature = "test-util")]
        if self.test_private_ip_allowlist.contains(&ip) {
            return true;
        }
        !is_blocked_ip(ip)
    }

    fn check_ip(&self, ip: IpAddr) -> Result<(), FetchError> {
        if self.ip_allowed(ip) {
            Ok(())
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

        let (host, address, is_ip_literal) = self.connect_ip(url).await?;
        let mut builder = Client::builder()
            .redirect(Policy::none())
            .timeout(self.config.timeout)
            .no_proxy();
        if !is_ip_literal {
            builder = builder.resolve(&host, address);
        }
        let client = builder
            .build()
            .map_err(|_| FetchError::Network("HTTP client initialization failed".into()))?;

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
        FetchError::Timeout
    } else {
        FetchError::Network("HTTP request failed".into())
    }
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
