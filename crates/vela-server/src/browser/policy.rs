use url::{Host, Url};

use super::{BrowserError, BrowserRole, SessionRequest};

pub(super) fn validate_session_request(request: &mut SessionRequest) -> Result<(), BrowserError> {
    if matches!(request.role, BrowserRole::Crawl | BrowserRole::News)
        && !request.cookies.is_empty()
    {
        return Err(BrowserError::Protocol(format!(
            "{:?} role cannot open a session with cookies",
            request.role
        )));
    }
    match request.role {
        BrowserRole::SiteAuth => {
            if request.allowed_hosts.is_empty() {
                return Err(BrowserError::Protocol(
                    "SiteAuth requires at least one allowed host".into(),
                ));
            }
            let normalized_hosts = request
                .allowed_hosts
                .iter()
                .map(|host| normalize_host(host))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    BrowserError::Protocol("SiteAuth allowed_hosts contains an invalid host".into())
                })?;
            if request
                .cookies
                .iter()
                .any(|cookie| !cookie_domain_allowed(&cookie.domain, &normalized_hosts))
            {
                return Err(BrowserError::Protocol(
                    "SiteAuth cookie domain is outside allowed_hosts".into(),
                ));
            }
            request.allowed_hosts = normalized_hosts;
        }
        BrowserRole::Crawl | BrowserRole::Trusted | BrowserRole::News
            if !request.allowed_hosts.is_empty() =>
        {
            return Err(BrowserError::Protocol(
                "allowed_hosts is only valid for SiteAuth".into(),
            ));
        }
        BrowserRole::Crawl | BrowserRole::Trusted | BrowserRole::News => {}
    }
    Ok(())
}

pub(super) fn url_host(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host()?;
    Some(host_to_string(host))
}

pub(super) fn host_is_allowed(host: &str, allowed_hosts: &[String]) -> bool {
    normalize_host(host).is_some_and(|host| allowed_hosts.iter().any(|allowed| allowed == &host))
}

fn cookie_domain_allowed(domain: &str, allowed_hosts: &[String]) -> bool {
    normalize_host(domain).is_some_and(|domain| {
        allowed_hosts.iter().any(|allowed| {
            domain == *allowed
                || allowed
                    .strip_suffix(&domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    })
}

fn normalize_host(value: &str) -> Option<String> {
    let value = value.strip_prefix('.').unwrap_or(value);
    if value.is_empty()
        || value.trim() != value
        || value.contains('/')
        || value.contains('@')
        || value.contains('?')
        || value.contains('#')
    {
        return None;
    }
    let authority = if value.matches(':').count() > 1 && !value.starts_with('[') {
        format!("[{value}]")
    } else {
        value.to_owned()
    };
    let url = Url::parse(&format!("https://{authority}/")).ok()?;
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    url.host().map(host_to_string)
}

fn host_to_string(host: Host<&str>) -> String {
    match host {
        Host::Domain(domain) => domain.trim_end_matches('.').to_ascii_lowercase(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => address.to_string(),
    }
}
