use std::time::Duration;

use http::{HeaderName, HeaderValue};
use thiserror::Error;
use web_crawl::{HttpAuth, HttpFetcher, HttpFetcherConfig};

use crate::database::{
    credentials,
    secrets::{SecretRef, SecretResolver},
};

use super::flow::{AuthSpec, CrawlFlow};
use super::site_auth::SiteSession;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FetcherBuildError {
    #[error("crawl credential is required")]
    NeedsCredential,
    #[error("login is not supported for this crawl flow")]
    NeedsLogin,
    #[error("crawl credential is unavailable")]
    CredentialUnavailable,
}

pub fn build(
    flow: &CrawlFlow,
    sealed_credential: Option<&str>,
    resolver: &dyn SecretResolver,
) -> Result<HttpFetcher, FetcherBuildError> {
    let auth = match &flow.auth {
        AuthSpec::None { .. } => None,
        AuthSpec::Header { header, scheme, .. } => {
            let Some(record) = sealed_credential else {
                return Err(FetcherBuildError::NeedsCredential);
            };
            let reference =
                credentials::reference(&format!("crawl_flow:{}", flow.id), Some(record), None)
                    .ok_or(FetcherBuildError::CredentialUnavailable)?;
            let reference = SecretRef::parse(reference)
                .map_err(|_| FetcherBuildError::CredentialUnavailable)?;
            let secret = resolver
                .resolve(&reference)
                .map_err(|_| FetcherBuildError::CredentialUnavailable)?;
            let mut value = HeaderValue::from_str(&match scheme {
                Some(scheme) => format!("{scheme} {}", secret.expose()),
                None => secret.expose().to_owned(),
            })
            .map_err(|_| FetcherBuildError::CredentialUnavailable)?;
            value.set_sensitive(true);
            let name = HeaderName::from_bytes(header.as_bytes())
                .map_err(|_| FetcherBuildError::CredentialUnavailable)?;
            Some(HttpAuth {
                hosts: flow.allowed_hosts.clone(),
                headers: vec![(name, value)],
            })
        }
        AuthSpec::CapturedCookies { .. } | AuthSpec::Form { .. } => {
            return Err(FetcherBuildError::NeedsLogin);
        }
    };
    Ok(HttpFetcher::new(HttpFetcherConfig {
        timeout: Duration::from_secs(20),
        max_html_bytes: 2 * 1024 * 1024,
        user_agent: "VelaCrawler/0.1.0".into(),
        max_redirects: 8,
        auth,
    }))
}

pub(super) fn build_with_session(
    flow: &CrawlFlow,
    session: &SiteSession,
) -> Result<HttpFetcher, FetcherBuildError> {
    if !session.belongs_to(&flow.id) || !matches!(&flow.auth, AuthSpec::CapturedCookies { .. }) {
        return Err(FetcherBuildError::NeedsLogin);
    }
    Ok(HttpFetcher::new(HttpFetcherConfig {
        timeout: Duration::from_secs(20),
        max_html_bytes: 2 * 1024 * 1024,
        user_agent: "VelaCrawler/0.1.0".into(),
        max_redirects: 8,
        auth: None,
    })
    .with_cookies(
        flow.allowed_hosts.clone(),
        session.http_cookies(&flow.allowed_hosts),
    ))
}

#[cfg(test)]
pub fn build_for_tests(
    flow: &CrawlFlow,
    sealed_credential: Option<&str>,
    resolver: &dyn SecretResolver,
) -> Result<HttpFetcher, FetcherBuildError> {
    Ok(build(flow, sealed_credential, resolver)?
        .allow_private_ip_for_tests(std::net::Ipv4Addr::LOCALHOST.into()))
}

#[cfg(test)]
pub(super) fn build_with_session_for_tests(
    flow: &CrawlFlow,
    session: &SiteSession,
) -> Result<HttpFetcher, FetcherBuildError> {
    Ok(build_with_session(flow, session)?
        .allow_private_ip_for_tests(std::net::Ipv4Addr::LOCALHOST.into()))
}
