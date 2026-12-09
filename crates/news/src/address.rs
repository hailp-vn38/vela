use std::net::{IpAddr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::lookup_host;
use url::{Host, Url};

use crate::NewsError;

pub(crate) async fn checked_http_url(
    raw: &str,
    allow_private_hosts: bool,
) -> Result<String, NewsError> {
    let url = Url::parse(raw).map_err(|_| NewsError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(NewsError::InvalidUrl);
    }
    if !allow_private_hosts {
        check_host(&url).await?;
    }
    Ok(url.to_string())
}

/// DNS resolver used by feed requests so every actual connection is checked,
/// including when a hostname changes addresses between validation and connect.
pub(crate) struct GuardedResolver {
    allow_private_hosts: bool,
}

impl GuardedResolver {
    pub(crate) fn new(allow_private_hosts: bool) -> Self {
        Self {
            allow_private_hosts,
        }
    }
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let allow_private_hosts = self.allow_private_hosts;
        Box::pin(async move {
            let addresses = lookup_host((host.as_str(), 0))
                .await
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)?
                .collect::<Vec<SocketAddr>>();
            let allowed = addresses
                .into_iter()
                .filter(|address| allow_private_hosts || !is_blocked_ip(address.ip()))
                .collect::<Vec<_>>();
            if allowed.is_empty() {
                return Err(
                    Box::new(std::io::Error::other("host has no allowed addresses"))
                        as Box<dyn std::error::Error + Send + Sync>,
                );
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

async fn check_host(url: &Url) -> Result<(), NewsError> {
    match url.host() {
        Some(Host::Ipv4(ip)) if is_blocked_ip(IpAddr::V4(ip)) => {
            return Err(NewsError::BlockedAddress);
        }
        Some(Host::Ipv6(ip)) if is_blocked_ip(IpAddr::V6(ip)) => {
            return Err(NewsError::BlockedAddress);
        }
        Some(Host::Domain(host)) => {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
                return Err(NewsError::BlockedAddress);
            }
            let port = url.port_or_known_default().ok_or(NewsError::InvalidUrl)?;
            if let Ok(addresses) = lookup_host((host.as_str(), port)).await {
                let addresses = addresses.collect::<Vec<SocketAddr>>();
                if !addresses.is_empty()
                    && addresses.iter().all(|address| is_blocked_ip(address.ip()))
                {
                    return Err(NewsError::BlockedAddress);
                }
            }
        }
        None => return Err(NewsError::InvalidUrl),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => {}
    }
    Ok(())
}

/// True for addresses news must never fetch: private, local, unspecified or multicast.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
        }
        IpAddr::V6(ip) => {
            if ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
            {
                return true;
            }
            ip.to_ipv4().is_some_and(|ipv4| {
                ipv4.is_private()
                    || ipv4.is_loopback()
                    || ipv4.is_link_local()
                    || ipv4.is_unspecified()
                    || ipv4.is_multicast()
            })
        }
    }
}
