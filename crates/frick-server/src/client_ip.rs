//! Trusted client-IP resolution for rate-limiting (FR-303).
//!
//! Behind a proxy/load balancer the socket peer is the proxy, and the real
//! client is in `X-Forwarded-For`. Trusting `X-Forwarded-For` unconditionally
//! lets any client spoof its IP (and defeat per-IP rate limits); trusting only
//! the socket peer breaks behind a proxy. The rule is: read `X-Forwarded-For`
//! **only when the immediate peer is a configured trusted proxy**, and then
//! take the **last hop that isn't a trusted proxy itself**. Proxies append the
//! address they saw to whatever the client sent, so the first entries are the
//! client's own claim.
//!
//! [`trusted_client_ip`] applies that rule, and the built-in auth limits use
//! it. A Rust backend's [`crate::boot::BootSeams::app_router`] handlers extract
//! the peer via `axum::extract::ConnectInfo<SocketAddr>` (the framework serves
//! with connect-info) and call [`trusted_client_ip`] with
//! [`crate::config::FrickConfig::trusted_proxies`].

use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

/// An IP CIDR (e.g. `10.0.0.0/8`, `2001:db8::/32`, or a bare host address which
/// is a `/32` / `/128`). Parsed from `FRICK_TRUSTED_PROXIES` at boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpCidr {
    addr: IpAddr,
    prefix: u8,
}

impl IpCidr {
    /// Parse `"<addr>"` or `"<addr>/<prefix>"`. A bare address is a host route
    /// (`/32` for IPv4, `/128` for IPv6).
    pub fn parse(value: &str) -> Result<Self, String> {
        let value = value.trim();
        let (addr_str, prefix) = match value.split_once('/') {
            Some((addr, prefix)) => {
                let prefix: u8 = prefix
                    .trim()
                    .parse()
                    .map_err(|_| format!("invalid CIDR prefix in \"{value}\""))?;
                (addr.trim(), Some(prefix))
            }
            None => (value, None),
        };
        let addr: IpAddr = addr_str
            .parse()
            .map_err(|_| format!("invalid IP address in \"{value}\""))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        if prefix > max {
            return Err(format!(
                "CIDR prefix /{prefix} exceeds /{max} in \"{value}\""
            ));
        }
        Ok(Self { addr, prefix })
    }

    /// `true` when `ip` falls within this CIDR (same family + matching prefix).
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = v4_mask(self.prefix);
                (u32::from(net) & mask) == (u32::from(ip) & mask)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = v6_mask(self.prefix);
                (u128::from(net) & mask) == (u128::from(ip) & mask)
            }
            _ => false,
        }
    }
}

fn v4_mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    }
}

fn v6_mask(prefix: u8) -> u128 {
    if prefix == 0 {
        0
    } else {
        u128::MAX << (128 - prefix)
    }
}

/// `true` when `peer` is inside any configured trusted-proxy CIDR. An
/// IPv4-mapped IPv6 address (how a dual-stack socket reports an IPv4 peer)
/// matches IPv4 CIDRs too.
#[must_use]
pub fn is_trusted_proxy(peer: IpAddr, trusted_proxies: &[IpCidr]) -> bool {
    let canonical = peer.to_canonical();
    trusted_proxies
        .iter()
        .any(|cidr| cidr.contains(peer) || cidr.contains(canonical))
}

/// The client IP *claimed* in headers — the first `X-Forwarded-For` hop, then
/// `X-Real-IP`. `None` when neither is present/parseable.
///
/// The client can write the first hop itself, even behind a trusted proxy, so
/// this is only good for display. For rate limits or access decisions use
/// [`trusted_client_ip`].
#[must_use]
pub fn client_ip_from_headers(headers: &HeaderMap) -> Option<IpAddr> {
    if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = forwarded.split(',').next()
        && let Ok(ip) = first.trim().parse::<IpAddr>()
    {
        return Some(ip);
    }
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
}

/// The rate-limit client IP. This is the spoofing-resistant key a per-IP
/// limiter should use.
///
/// - The socket `peer` itself, unless it is a configured trusted proxy.
/// - Otherwise the last `X-Forwarded-For` hop that isn't a trusted proxy. When
///   all of them are trusted, the first one. Reading stops at a hop that isn't
///   an address, because nothing before it can be vouched for.
/// - Without any `X-Forwarded-For`, the `X-Real-IP` the proxy set.
///
/// Every proxy on the way has to be in `trusted_proxies`, or the unlisted one
/// nearest to the server is taken for the client.
#[must_use]
pub fn trusted_client_ip(headers: &HeaderMap, peer: IpAddr, trusted_proxies: &[IpCidr]) -> IpAddr {
    let mut client = peer.to_canonical();
    if !is_trusted_proxy(peer, trusted_proxies) {
        return client;
    }
    if !headers.contains_key("x-forwarded-for") {
        let real = headers.get_all("x-real-ip").iter().next_back();
        return real.and_then(|v| parse_hop(v.as_bytes())).unwrap_or(client);
    }
    // A proxy may add a header line of its own rather than extend the client's,
    // so all lines count, as one list.
    let hops = headers.get_all("x-forwarded-for").iter().rev();
    for hop in hops.flat_map(|line| line.as_bytes().rsplit(|byte| *byte == b',')) {
        let Some(ip) = parse_hop(hop) else {
            break;
        };
        client = ip;
        if !is_trusted_proxy(ip, trusted_proxies) {
            break;
        }
    }
    client
}

/// One forwarded address. Some proxies append the port as well.
fn parse_hop(hop: &[u8]) -> Option<IpAddr> {
    let hop = std::str::from_utf8(hop).ok()?.trim();
    let ip = hop
        .parse::<IpAddr>()
        .or_else(|_| hop.parse::<SocketAddr>().map(|address| address.ip()))
        .ok()?;
    Some(ip.to_canonical())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn headers_xff(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", value.parse().unwrap());
        h
    }

    #[test]
    fn cidr_contains_matches_v4_and_v6_prefixes() {
        let v4 = IpCidr::parse("10.0.0.0/8").unwrap();
        assert!(v4.contains(ip("10.5.6.7")));
        assert!(!v4.contains(ip("11.0.0.1")));
        let host = IpCidr::parse("192.168.1.1").unwrap();
        assert!(host.contains(ip("192.168.1.1")));
        assert!(!host.contains(ip("192.168.1.2")));
        let v6 = IpCidr::parse("2001:db8::/32").unwrap();
        assert!(v6.contains(ip("2001:db8:1234::1")));
        assert!(!v6.contains(ip("2001:dead::1")));
    }

    #[test]
    fn cidr_parse_rejects_bad_input() {
        assert!(IpCidr::parse("nonsense").is_err());
        assert!(IpCidr::parse("10.0.0.0/33").is_err());
        assert!(IpCidr::parse("10.0.0.0/x").is_err());
    }

    #[test]
    fn trusts_forwarded_header_only_from_a_trusted_peer() {
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        let headers = headers_xff("203.0.113.9, 10.0.0.2");

        // Peer is the trusted proxy → trust the forwarded client.
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &trusted),
            ip("203.0.113.9")
        );
        // Peer is NOT trusted → ignore the header, key by the socket peer.
        assert_eq!(
            trusted_client_ip(&headers, ip("198.51.100.7"), &trusted),
            ip("198.51.100.7")
        );
        // No trusted proxies configured → always the peer.
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &[]),
            ip("10.0.0.2")
        );
    }

    #[test]
    fn uses_the_last_untrusted_hop_not_what_the_visitor_sent() {
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        let resolve =
            |value: &str| trusted_client_ip(&headers_xff(value), ip("10.0.0.2"), &trusted);

        // The visitor sent the first entry, and the proxy appended the second.
        assert_eq!(resolve("203.0.113.9, 198.51.100.7"), ip("198.51.100.7"));
        // Trusted hops on the way are skipped.
        assert_eq!(
            resolve("203.0.113.9, 198.51.100.7, 10.0.0.3, 10.0.0.2"),
            ip("198.51.100.7")
        );
        // Every hop is trusted: the request started inside the network.
        assert_eq!(resolve("10.0.0.9, 10.0.0.3"), ip("10.0.0.9"));
        // Nothing past an unreadable entry is believed.
        assert_eq!(resolve("203.0.113.9, unknown, 10.0.0.3"), ip("10.0.0.3"));
        assert_eq!(resolve("203.0.113.9, unknown"), ip("10.0.0.2"));
        // Some proxies append the port too.
        assert_eq!(resolve("198.51.100.7:4711"), ip("198.51.100.7"));
        assert_eq!(resolve("[2001:db8::7]:4711"), ip("2001:db8::7"));
    }

    #[test]
    fn reads_every_forwarded_header_line() {
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        // The proxy added a line of its own instead of extending the visitor's.
        let mut headers = headers_xff("203.0.113.9");
        headers.append("x-forwarded-for", "198.51.100.7".parse().unwrap());
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &trusted),
            ip("198.51.100.7")
        );
        // Bytes that aren't text in the visitor's part don't hide the proxy's.
        let mut headers = HeaderMap::new();
        let value = axum::http::HeaderValue::from_bytes(b"\xff, 198.51.100.7").unwrap();
        headers.insert("x-forwarded-for", value);
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &trusted),
            ip("198.51.100.7")
        );
    }

    #[test]
    fn real_ip_counts_only_without_a_forwarded_header() {
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "198.51.100.7".parse().unwrap());
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &trusted),
            ip("198.51.100.7")
        );
        headers.insert("x-forwarded-for", "unknown".parse().unwrap());
        assert_eq!(
            trusted_client_ip(&headers, ip("10.0.0.2"), &trusted),
            ip("10.0.0.2")
        );
    }

    #[test]
    fn a_dual_stack_socket_still_matches_ipv4_proxies() {
        // A server bound to `::` sees IPv4 peers as `::ffff:a.b.c.d`.
        let trusted = vec![IpCidr::parse("10.0.0.0/8").unwrap()];
        let headers = headers_xff("198.51.100.7");
        assert_eq!(
            trusted_client_ip(&headers, ip("::ffff:10.0.0.2"), &trusted),
            ip("198.51.100.7")
        );
        assert_eq!(
            trusted_client_ip(&headers, ip("::ffff:192.0.2.1"), &trusted),
            ip("192.0.2.1")
        );
    }
}
