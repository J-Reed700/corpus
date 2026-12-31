//! The private-address guard (CWE-918), for every client that opens an
//! address a stranger chose: a web page, a picture in a code review.
//!
//! [`PublicOnlyResolver`] refuses a name that resolves to this machine or the
//! person's network and hands the connector exactly the addresses it checked,
//! so a second lookup cannot rebind to a private one. An address given as a
//! number never reaches a resolver: the caller refuses one with
//! [`is_blocked_ip`] before asking.

use sourcework_core::shared::error::{AppError, Result};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Whether `ip` is loopback, private, link-local, shared, reserved or
/// otherwise not on the public internet.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local() // 169.254/16, cloud metadata included
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0 // 0.0.0.0/8: "this network", which reaches localhost on some stacks
        || (a == 100 && (b & 0xc0) == 64) // 100.64/10: carrier-grade NAT, Tailscale
        || (a == 198 && (b & 0xfe) == 18) // 198.18/15: benchmarking, used inside some networks
        || a >= 240 // 240/4: reserved (255.255.255.255 is the broadcast above)
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    // `::ffff:192.168.1.1` is the IPv4 address wearing an IPv6 costume.
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    let s = ip.segments();
    // `::a.b.c.d` (deprecated IPv4-compatible, and `::` and `::1` with them)
    // is no address a public host has.
    if s[..6] == [0; 6] {
        return true;
    }
    // The NAT64 prefix `64:ff9b::/96` and 6to4's `2002::/16` are translated to
    // the IPv4 address they carry; `64:ff9b:1::/48` is local to a network.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_blocked_ipv4(embedded_ipv4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return is_blocked_ipv4(embedded_ipv4(s[1], s[2]));
    }
    if s[..3] == [0x64, 0xff9b, 1] {
        return true;
    }
    ip.is_multicast()
        || s[0] & 0xfe00 == 0xfc00 // fc00::/7, unique local (cloud metadata fd00:ec2::254 included)
        || s[0] & 0xffc0 == 0xfe80 // fe80::/10, link-local
        || s[0] & 0xffc0 == 0xfec0 // fec0::/10, site-local (deprecated, still routed on some networks)
}

/// The IPv4 address two IPv6 segments hold.
fn embedded_ipv4(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

pub fn refuse_blocked_addresses(host: &str, resolved: &[SocketAddr]) -> Result<()> {
    if resolved.is_empty() {
        return Err(AppError::InvalidUrl(format!(
            "No IP addresses resolved for hostname: {host}"
        )));
    }
    let blocked: Vec<String> = resolved
        .iter()
        .filter(|addr| is_blocked_ip(addr.ip()))
        .map(|addr| addr.ip().to_string())
        .collect();
    if !blocked.is_empty() {
        return Err(AppError::InvalidUrl(format!(
            "Hostname {host} resolves to blocked IP(s): {}. Access to private networks is not allowed.",
            blocked.join(", ")
        )));
    }
    Ok(())
}

/// Resolve `host` without blocking the runtime and refuse it if any address
/// it resolves to is blocked. Any, not all: a name that answers with one
/// public and one private address can be steered to the private one.
pub async fn resolve_public(host: &str, port: u16) -> Result<Vec<SocketAddr>> {
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| AppError::InvalidUrl(format!("Failed to resolve hostname {host}: {e}")))?
        .collect();
    refuse_blocked_addresses(host, &resolved)?;
    Ok(resolved)
}

/// Whether `ip` is a link-local, cloud-metadata, or unspecified address that
/// must never be reached even by user-configured local/LAN endpoints (such as
/// custom search tools or local SearXNG instances).
///
/// Blocks `169.254.0.0/16`, `0.0.0.0/8`, `fe80::/10`, `fd00:ec2::254`, `::`,
/// and IPv4-mapped/IPv4-compatible/NAT64/6to4 encodings of those IPv4 ranges,
/// while still permitting explicit loopback (`127.0.0.1`, `::1`) and RFC 1918
/// LAN hosts that users run local services on.
pub fn is_metadata_or_link_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_metadata_or_link_local_ipv4(v4),
        IpAddr::V6(v6) => is_metadata_or_link_local_ipv6(v6),
    }
}

fn is_metadata_or_link_local_ipv4(ip: Ipv4Addr) -> bool {
    let [a, ..] = ip.octets();
    ip.is_link_local() // 169.254.0.0/16 (AWS/GCP/Azure IMDS)
        || a == 0 // 0.0.0.0/8 ("this network" / unspecified)
}

fn is_metadata_or_link_local_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() {
        return true;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_metadata_or_link_local_ipv4(v4);
    }
    let s = ip.segments();
    // Deprecated IPv4-compatible (`::a.b.c.d`) except explicit `::1` loopback.
    if s[..6] == [0; 6] && ip != Ipv6Addr::LOCALHOST {
        return is_metadata_or_link_local_ipv4(embedded_ipv4(s[6], s[7]));
    }
    // NAT64 `64:ff9b::/96` and 6to4 `2002::/16` carrying a blocked IPv4 address.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_metadata_or_link_local_ipv4(embedded_ipv4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return is_metadata_or_link_local_ipv4(embedded_ipv4(s[1], s[2]));
    }
    // AWS IPv6 IMDS (`fd00:ec2::254`) and IPv6 link-local (`fe80::/10`).
    ip == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254) || s[0] & 0xffc0 == 0xfe80
}

/// Well-known cloud instance metadata hostnames blocked unconditionally.
pub fn is_metadata_hostname(host: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "metadata.google.internal"
            | "metadata.goog"
            | "metadata.azure.internal"
            | "instance-data"
            | "instance-data.ec2.internal"
    ) || normalized.ends_with(".metadata.google.internal")
}

/// Pre-send validation for a user-configured instance endpoint URL (custom
/// query tool, local SearXNG, etc.): requires `http`/`https` with a host,
/// rejects embedded URL userinfo (`user:pass@host`), and unconditionally
/// refuses cloud-metadata, link-local, and unspecified IP targets.
pub fn validate_instance_endpoint_url(url: &url::Url) -> Result<()> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::InvalidInput(format!(
            "Unsupported URL scheme '{}'. Use http or https.",
            url.scheme()
        )));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::InvalidInput(
            "Credentials in URL are not allowed.".to_string(),
        ));
    }
    match url.host() {
        None => Err(AppError::InvalidInput(
            "Endpoint URL must include a host.".to_string(),
        )),
        Some(url::Host::Ipv4(ip)) if is_metadata_or_link_local_ip(IpAddr::V4(ip)) => {
            Err(AppError::InvalidInput(
                "Endpoint URL cannot target link-local, unspecified, or cloud metadata addresses."
                    .to_string(),
            ))
        }
        Some(url::Host::Ipv6(ip)) if is_metadata_or_link_local_ip(IpAddr::V6(ip)) => {
            Err(AppError::InvalidInput(
                "Endpoint URL cannot target link-local, unspecified, or cloud metadata addresses."
                    .to_string(),
            ))
        }
        Some(url::Host::Domain(domain)) if is_metadata_hostname(domain) => {
            Err(AppError::InvalidInput(
                "Endpoint URL cannot target cloud metadata hostnames.".to_string(),
            ))
        }
        Some(_) => Ok(()),
    }
}

/// A DNS resolver for user-configured local/LAN endpoints (custom tools,
/// SearXNG): allows loopback and LAN addresses the user explicitly targets,
/// while unconditionally refusing cloud-metadata, link-local, and unspecified
/// ranges so DNS rebinding cannot reach IMDS (`169.254.169.254`, `fd00:ec2::254`,
/// `fe80::/10`, `0.0.0.0/8`).
pub struct NoMetadataResolver;

/// The addresses of `host` a user-configured endpoint may be reached at.
///
/// Drops the blocked ones instead of refusing the name: a machine on the
/// person's network usually answers mDNS with its `fe80::` address beside its
/// LAN one. The connector is handed exactly what is returned here, so it can
/// never be steered to an address that was dropped.
fn without_metadata_addresses(
    host: &str,
    resolved: Vec<SocketAddr>,
) -> std::result::Result<Vec<SocketAddr>, String> {
    if resolved.is_empty() {
        return Err(format!("No IP addresses resolved for hostname: {host}"));
    }
    let reachable: Vec<SocketAddr> = resolved
        .into_iter()
        .filter(|addr| !is_metadata_or_link_local_ip(addr.ip()))
        .collect();
    if reachable.is_empty() {
        return Err(format!(
            "Hostname {host} resolves only to link-local, unspecified, or metadata addresses, which are blocked."
        ));
    }
    Ok(reachable)
}

impl reqwest::dns::Resolve for NoMetadataResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        Box::pin(async move {
            if is_metadata_hostname(&host) {
                return Err(format!("Access to cloud metadata hostname blocked: {host}").into());
            }
            let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| format!("Failed to resolve hostname {host}: {e}"))?
                .collect();
            let reachable = without_metadata_addresses(&host, resolved)?;
            Ok(Box::new(reachable.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A DNS resolver for a client that must stay on the public internet: an address in a blocked range fails the
/// lookup, so neither the first request nor any redirect hop can connect to
/// one, and the connector uses exactly the addresses checked here.
pub struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        Box::pin(async move {
            if host == "localhost" || host.ends_with(".localhost") {
                return Err(format!("Access to localhost blocked: {host}").into());
            }
            // The connector sets the port itself; 0 is a placeholder.
            let addrs: Vec<SocketAddr> =
                resolve_public(&host, 0).await.map_err(|e| e.to_string())?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_and_link_local_guard_blocks_imds_and_allows_local_services() {
        for blocked in [
            "169.254.169.254",
            "169.254.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "::",
            "fe80::1",
            "febf::abcd",
            "fd00:ec2::254",
            "::ffff:169.254.169.254",
            "::ffff:0.0.0.0",
            "64:ff9b::169.254.169.254",
            "2002:a9fe:a9fe::1",
        ] {
            let ip: IpAddr = blocked.parse().unwrap();
            assert!(
                is_metadata_or_link_local_ip(ip),
                "{blocked} must be blocked by metadata/link-local guard"
            );
        }

        for allowed in [
            "127.0.0.1",
            "::1",
            "192.168.1.50",
            "10.0.0.5",
            "93.184.216.34",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(
                !is_metadata_or_link_local_ip(ip),
                "{allowed} must remain allowed for user-configured local/public endpoints"
            );
        }
    }

    #[test]
    fn a_lan_host_that_also_answers_link_local_is_reached_at_its_lan_address() {
        let address = |ip: &str| SocketAddr::new(ip.parse().unwrap(), 0);
        let reached = without_metadata_addresses(
            "nas.local",
            vec![address("fe80::1"), address("192.168.1.20")],
        );
        assert_eq!(reached, Ok(vec![address("192.168.1.20")]));

        for blocked in ["169.254.169.254", "fd00:ec2::254", "fe80::1", "0.0.0.0"] {
            assert!(without_metadata_addresses("evil.test", vec![address(blocked)]).is_err());
        }
        assert!(without_metadata_addresses("nowhere.test", Vec::new()).is_err());
    }

    #[test]
    fn validate_instance_endpoint_url_rejects_userinfo_and_metadata_targets() {
        for bad in [
            "http://user:pass@127.0.0.1:8080/search",
            "https://alice@example.com/search",
            "http://169.254.169.254/latest/meta-data/",
            "http://0.0.0.0:8080/search",
            "http://[fe80::1]/",
            "http://[fd00:ec2::254]/latest/meta-data/",
            "http://[::ffff:169.254.169.254]/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "ftp://example.com/search",
        ] {
            let url = url::Url::parse(bad).unwrap();
            assert!(
                validate_instance_endpoint_url(&url).is_err(),
                "{bad} must be rejected"
            );
        }

        for good in [
            "http://127.0.0.1:8080/search",
            "http://localhost:8080/search",
            "https://search.example.org/api?lang=en",
        ] {
            let url = url::Url::parse(good).unwrap();
            assert!(
                validate_instance_endpoint_url(&url).is_ok(),
                "{good} should be accepted"
            );
        }
    }
}
