use std::net::{IpAddr, Ipv4Addr};

/// True for addresses the server must never fetch on behalf of a page, feed or model: private,
/// loopback, link-local, carrier-grade NAT (also VPN overlays), unspecified or multicast.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_blocked_ipv4(ip),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.to_ipv4().is_some_and(is_blocked_ipv4)
        }
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || (first == 100 && (64..128).contains(&second))
}

#[cfg(test)]
mod tests {
    use super::is_blocked_ip;

    #[test]
    fn only_public_addresses_are_allowed() {
        for blocked in [
            "10.0.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "100.127.255.255",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fd00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:192.168.1.1",
            "::ffff:100.100.0.1",
        ] {
            assert!(is_blocked_ip(blocked.parse().unwrap()), "{blocked}");
        }
        for allowed in ["1.1.1.1", "100.63.0.1", "100.128.0.1", "2606:4700::1111"] {
            assert!(!is_blocked_ip(allowed.parse().unwrap()), "{allowed}");
        }
    }
}
