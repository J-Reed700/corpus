//! Proxy-aware DNS resolver for model downloads.
//!
//! Enforces [`PublicOnlyResolver`] on all direct connections and redirects
//! (blocking loopback, private, link-local, and reserved DNS results / DNS
//! rebinding, CWE-918), while allowing explicitly configured system or
//! environment proxy hostnames (which frequently resolve to RFC1918 or
//! loopback addresses) to resolve normally.

use lattice_core::shared::http::public_only::PublicOnlyResolver;
use reqwest::dns::Resolve;
use std::collections::HashSet;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tokio::sync::OnceCell;
use url::Url;

#[cfg(any(target_os = "macos", windows))]
use lattice_core::shared::process::BoundCommand;
#[cfg(any(target_os = "macos", windows))]
use std::time::Duration;

#[cfg(any(target_os = "macos", windows))]
const OS_PROXY_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
enum ProxyEndpoint {
    Domain(String),
    IpLiteral,
}

fn parse_proxy_endpoint(raw: &str) -> Option<ProxyEndpoint> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Bare IP literal (e.g. macOS `HTTPSProxy : 10.0.0.1` or `::1`).
    if trimmed.parse::<IpAddr>().is_ok() {
        return Some(ProxyEndpoint::IpLiteral);
    }

    // Match `hyper-util`'s proxy URI parsing: an explicit scheme must be
    // HTTP(S) or SOCKS; a bare `host:port` or `host` defaults to `http://`.
    let parsed = if trimmed.contains("://") {
        let url = Url::parse(trimmed).ok()?;
        if !matches!(
            url.scheme(),
            "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
        ) {
            return None;
        }
        url
    } else {
        Url::parse(&format!("http://{trimmed}")).ok()?
    };

    match parsed.host()? {
        url::Host::Domain(domain) => {
            let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
            if normalized.is_empty() {
                None
            } else if normalized.parse::<IpAddr>().is_ok() {
                Some(ProxyEndpoint::IpLiteral)
            } else {
                Some(ProxyEndpoint::Domain(normalized))
            }
        }
        url::Host::Ipv4(_) | url::Host::Ipv6(_) => Some(ProxyEndpoint::IpLiteral),
    }
}

fn first_env(get_env: &impl Fn(&str) -> Option<String>, names: &[&str]) -> String {
    for name in names {
        if let Some(value) = get_env(name) {
            return value;
        }
    }
    String::new()
}

fn system_proxy_disabled(get_env: &impl Fn(&str) -> Option<String>) -> bool {
    get_env("LATTICE_DISABLE_SYSTEM_PROXY")
        .map(|value| value != "0" && !value.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
}

fn proxy_hosts_from_raw(https_raw: &str, all_raw: &str) -> HashSet<String> {
    let mut hosts = HashSet::new();
    if let Some(ProxyEndpoint::Domain(host)) =
        parse_proxy_endpoint(https_raw).or_else(|| parse_proxy_endpoint(all_raw))
    {
        hosts.insert(host);
    }
    hosts
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_scutil_https_proxy(output: &str) -> Option<String> {
    let mut https_enabled = false;
    let mut https_proxy: Option<&str> = None;

    for line in output.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "HTTPSEnable" => https_enabled = value == "1",
            "HTTPSProxy" if !value.is_empty() => https_proxy = Some(value),
            _ => {}
        }
    }

    if https_enabled {
        https_proxy.map(ToOwned::to_owned)
    } else {
        None
    }
}

#[cfg(any(windows, test))]
fn parse_windows_reg_https_proxy(output: &str) -> Option<String> {
    let mut proxy_enabled = false;
    let mut proxy_server: Option<&str> = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("ProxyEnable")
            .filter(|rest| rest.starts_with(char::is_whitespace))
        {
            if let Some((_, val)) = rest.split_once("REG_DWORD") {
                let val = val.trim();
                let hex_value = val.strip_prefix("0x").or_else(|| val.strip_prefix("0X"));
                let parsed = if let Some(hex) = hex_value {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    val.parse::<u32>().ok()
                };
                proxy_enabled = parsed.unwrap_or(0) != 0;
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("ProxyServer")
            .filter(|rest| rest.starts_with(char::is_whitespace))
        {
            if let Some((_, val)) = rest.split_once("REG_SZ") {
                let val = val.trim();
                if !val.is_empty() {
                    proxy_server = Some(val);
                }
            }
        }
    }

    if !proxy_enabled {
        return None;
    }

    let raw = proxy_server?;
    if !raw.contains("://") && raw.contains('=') {
        // Per-scheme syntax: e.g. `http=proxy1:8080;https=proxy2:8443`
        for entry in raw.split(';') {
            let Some((scheme, target)) = entry.trim().split_once('=') else {
                continue;
            };
            if scheme.trim().eq_ignore_ascii_case("https") {
                let target = target.trim();
                if !target.is_empty() {
                    return Some(target.to_string());
                }
            }
        }
        None
    } else {
        Some(raw.to_string())
    }
}

#[cfg(target_os = "macos")]
async fn os_https_proxy() -> Option<String> {
    let cmd = BoundCommand::new("/usr/sbin/scutil").arg("--proxy");
    let output = match tokio::time::timeout(OS_PROXY_PROBE_TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) if output.status.success() => output,
        _ => return None,
    };
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_macos_scutil_https_proxy(&stdout)
}

#[cfg(windows)]
async fn os_https_proxy() -> Option<String> {
    let cmd = BoundCommand::new("reg").args([
        "query",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
    ]);
    let output = match tokio::time::timeout(OS_PROXY_PROBE_TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) if output.status.success() => output,
        _ => return None,
    };
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_windows_reg_https_proxy(&stdout)
}

#[cfg(not(any(target_os = "macos", windows)))]
async fn os_https_proxy() -> Option<String> {
    None
}

enum ProxyConfigSource {
    /// Already resolved eagerly (explicit hosts, disabled proxy, or env `HTTPS_PROXY` set).
    Resolved,
    /// Deferred until first DNS lookup so OS proxy inspection runs via async `BoundCommand`.
    DeferredOs { all_proxy_raw: String },
}

struct ProxyResolverInner {
    allowed_proxy_hosts: OnceCell<HashSet<String>>,
    source: ProxyConfigSource,
}

impl ProxyResolverInner {
    async fn allowed_proxy_hosts_with<F, Fut>(&self, fetch_os_proxy: F) -> &HashSet<String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Option<String>>,
    {
        let source = &self.source;
        self.allowed_proxy_hosts
            .get_or_init(|| async move {
                match source {
                    ProxyConfigSource::Resolved => HashSet::new(),
                    ProxyConfigSource::DeferredOs { all_proxy_raw } => {
                        let os_raw = fetch_os_proxy().await.unwrap_or_default();
                        proxy_hosts_from_raw(&os_raw, all_proxy_raw)
                    }
                }
            })
            .await
    }

    async fn allowed_proxy_hosts(&self) -> &HashSet<String> {
        self.allowed_proxy_hosts_with(os_https_proxy).await
    }
}

/// DNS resolver for model downloads that enforces [`PublicOnlyResolver`] on all
/// direct connections and redirects while allowing explicitly configured
/// system/environment proxy hostnames (which frequently resolve to RFC1918 or
/// loopback addresses) to resolve normally.
///
/// Note: IP-literal proxies (e.g. `http://10.0.0.1:8080` or
/// `http://127.0.0.1:7890`) bypass `reqwest`'s DNS resolver inside `hyper-util`,
/// so only proxy *hostnames* need an explicit exemption here.
pub(super) struct ProxyAwarePublicResolver {
    inner: Arc<ProxyResolverInner>,
}

impl ProxyAwarePublicResolver {
    pub(super) fn from_system() -> Self {
        Self::from_env(|name| std::env::var(name).ok())
    }

    fn from_env(get_env: impl Fn(&str) -> Option<String>) -> Self {
        // Match `reqwest_client_builder()` (which calls `.no_proxy()` when
        // `LATTICE_DISABLE_SYSTEM_PROXY` is truthy) and `hyper-util`'s CGI guard
        // (`REQUEST_METHOD` disables env/system proxies).
        if system_proxy_disabled(&get_env) || get_env("REQUEST_METHOD").is_some() {
            return Self::with_allowed_proxy_hosts(HashSet::new());
        }

        // Mirror `hyper-util`'s `Matcher::from_system()` precedence for `https://`:
        // `HTTPS_PROXY`/`https_proxy`, falling back to OS proxy when empty, then
        // `ALL_PROXY`/`all_proxy`.
        let https_raw = first_env(&get_env, &["HTTPS_PROXY", "https_proxy"]);
        let all_raw = first_env(&get_env, &["ALL_PROXY", "all_proxy"]);
        if !https_raw.is_empty() {
            return Self::with_allowed_proxy_hosts(proxy_hosts_from_raw(&https_raw, &all_raw));
        }

        Self {
            inner: Arc::new(ProxyResolverInner {
                allowed_proxy_hosts: OnceCell::new(),
                source: ProxyConfigSource::DeferredOs {
                    all_proxy_raw: all_raw,
                },
            }),
        }
    }

    fn with_allowed_proxy_hosts(allowed_proxy_hosts: HashSet<String>) -> Self {
        Self {
            inner: Arc::new(ProxyResolverInner {
                allowed_proxy_hosts: OnceCell::new_with(Some(allowed_proxy_hosts)),
                source: ProxyConfigSource::Resolved,
            }),
        }
    }
}

impl Resolve for ProxyAwarePublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        let inner = Arc::clone(&self.inner);
        let fallback = PublicOnlyResolver.resolve(name);
        Box::pin(async move {
            let allowed_proxy_hosts = inner.allowed_proxy_hosts().await;
            if allowed_proxy_hosts.contains(&host) {
                // The connector sets the port itself; 0 is a placeholder.
                let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                    .await
                    .map_err(|e| format!("Failed to resolve proxy hostname {host}: {e}"))?
                    .collect();
                if addrs.is_empty() {
                    return Err(
                        format!("No IP addresses resolved for proxy hostname: {host}").into(),
                    );
                }
                return Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs);
            }
            fallback.await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lattice_core::shared::error::WithCauses;
    use lattice_core::shared::http::reqwest_client_builder;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn hosts_for(pairs: &[(&str, &str)], os: Option<&str>) -> HashSet<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let os_owned = os.map(ToOwned::to_owned);
        let resolver = ProxyAwarePublicResolver::from_env(move |k| map.get(k).cloned());
        resolver
            .inner
            .allowed_proxy_hosts_with(|| async move { os_owned })
            .await
            .clone()
    }

    #[tokio::test]
    async fn proxy_aware_resolver_blocks_private_resolution_on_direct_connections() {
        let resolver = ProxyAwarePublicResolver::with_allowed_proxy_hosts(HashSet::new());
        for blocked in ["localhost", "LOCALHOST.", "sub.localhost"] {
            let name: reqwest::dns::Name = blocked.parse().unwrap();
            assert!(
                resolver.resolve(name).await.is_err(),
                "direct connection resolver must block private host '{blocked}'"
            );
        }
    }

    #[tokio::test]
    async fn proxy_aware_resolver_allows_configured_proxy_host_while_blocking_other_private_hosts()
    {
        let resolver = ProxyAwarePublicResolver::with_allowed_proxy_hosts(HashSet::from([
            "localhost".to_string(),
        ]));

        // Exact configured proxy hostname (case-insensitive, trailing dot stripped) resolves.
        for allowed in ["localhost", "LOCALHOST."] {
            let name: reqwest::dns::Name = allowed.parse().unwrap();
            let addrs: Vec<SocketAddr> = resolver.resolve(name).await.unwrap().collect();
            assert!(
                !addrs.is_empty(),
                "configured proxy hostname '{allowed}' should resolve"
            );
        }

        // Unconfigured private hosts remain blocked even when a proxy host is configured.
        let other: reqwest::dns::Name = "sub.localhost".parse().unwrap();
        assert!(
            resolver.resolve(other).await.is_err(),
            "non-proxy private host must still be blocked by PublicOnlyResolver"
        );
    }

    #[tokio::test]
    async fn configured_https_proxy_hosts_respects_precedence_and_disable_flags() {
        // No proxy anywhere -> empty set.
        assert!(hosts_for(&[], None).await.is_empty());

        // HTTPS_PROXY hostname (with credentials, uppercase, trailing dot) is normalized.
        let normalized = hosts_for(
            &[("HTTPS_PROXY", "http://user:pass@PROXY.CORP.LOCAL.:8080")],
            None,
        )
        .await;
        assert_eq!(normalized, HashSet::from(["proxy.corp.local".to_string()]));

        // Bare host:port without scheme works like hyper-util.
        let bare = hosts_for(&[("https_proxy", "proxy.internal:3128")], None).await;
        assert_eq!(bare, HashSet::from(["proxy.internal".to_string()]));

        // IP-literal HTTPS_PROXY takes precedence over ALL_PROXY and exempts no domain.
        let ip_literal = hosts_for(
            &[
                ("HTTPS_PROXY", "http://10.0.0.1:8080"),
                ("ALL_PROXY", "http://fallback.corp.local:8080"),
            ],
            None,
        )
        .await;
        assert!(ip_literal.is_empty());

        // Falls back to ALL_PROXY when HTTPS_PROXY and OS proxy are absent.
        let all_env = [("ALL_PROXY", "socks5://socks.corp.local:1080")];
        let all_proxy = hosts_for(&all_env, None).await;
        assert_eq!(all_proxy, HashSet::from(["socks.corp.local".to_string()]));

        // Uses OS proxy when env HTTPS_PROXY is unset; env HTTPS_PROXY overrides OS proxy.
        let from_os = hosts_for(&[], Some("os-proxy.corp.local:8080")).await;
        assert_eq!(from_os, HashSet::from(["os-proxy.corp.local".to_string()]));

        let env_overrides_os = hosts_for(
            &[("HTTPS_PROXY", "http://env-proxy.corp.local:8080")],
            Some("os-proxy.corp.local:8080"),
        )
        .await;
        assert_eq!(
            env_overrides_os,
            HashSet::from(["env-proxy.corp.local".to_string()])
        );

        // LATTICE_DISABLE_SYSTEM_PROXY disables proxy exemptions unless "0" or "false".
        let disabled = hosts_for(
            &[
                ("LATTICE_DISABLE_SYSTEM_PROXY", "1"),
                ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
            ],
            Some("os-proxy.corp.local:8080"),
        )
        .await;
        assert!(disabled.is_empty());

        let disable_false = hosts_for(
            &[
                ("LATTICE_DISABLE_SYSTEM_PROXY", "false"),
                ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
            ],
            None,
        )
        .await;
        assert_eq!(
            disable_false,
            HashSet::from(["proxy.corp.local".to_string()])
        );

        // CGI REQUEST_METHOD guard disables env/system proxies just like hyper-util.
        let cgi_disabled = hosts_for(
            &[
                ("REQUEST_METHOD", "GET"),
                ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
            ],
            Some("os-proxy.corp.local:8080"),
        )
        .await;
        assert!(cgi_disabled.is_empty());

        // Unsupported proxy scheme is ignored.
        let ftp_env = [("HTTPS_PROXY", "ftp://proxy.corp.local:21")];
        let unsupported = hosts_for(&ftp_env, None).await;
        assert!(unsupported.is_empty());

        // OS proxy probe is skipped when env HTTPS_PROXY already decides the outcome,
        // and cached once when consulted lazily.
        let probes = Arc::new(AtomicUsize::new(0));
        let env_resolver = ProxyAwarePublicResolver::from_env(|key| {
            (key == "HTTPS_PROXY").then(|| "http://env.corp.local:8080".to_string())
        });
        let probes_ref = Arc::clone(&probes);
        let _ = env_resolver
            .inner
            .allowed_proxy_hosts_with(|| async move {
                probes_ref.fetch_add(1, Ordering::SeqCst);
                Some("os.corp.local:8080".to_string())
            })
            .await;
        assert_eq!(probes.load(Ordering::SeqCst), 0);

        let deferred = ProxyAwarePublicResolver::from_env(|_| None);
        for _ in 0..2 {
            let probes_ref = Arc::clone(&probes);
            let hosts = deferred
                .inner
                .allowed_proxy_hosts_with(|| async move {
                    probes_ref.fetch_add(1, Ordering::SeqCst);
                    Some("os.corp.local:8080".to_string())
                })
                .await;
            assert_eq!(hosts, &HashSet::from(["os.corp.local".to_string()]));
        }
        assert_eq!(probes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn os_proxy_parsers_extract_https_proxy_endpoints() {
        let mac_enabled = "\
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 8080
  HTTPProxy : http.corp.local
  HTTPSEnable : 1
  HTTPSPort : 8443
  HTTPSProxy : https.corp.local
}";
        assert_eq!(
            parse_macos_scutil_https_proxy(mac_enabled).as_deref(),
            Some("https.corp.local")
        );

        let mac_disabled = "\
<dictionary> {
  HTTPSEnable : 0
  HTTPSProxy : https.corp.local
}";
        assert_eq!(parse_macos_scutil_https_proxy(mac_disabled), None);

        let win_single = "\
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    proxy.corp.local:8080
";
        assert_eq!(
            parse_windows_reg_https_proxy(win_single).as_deref(),
            Some("proxy.corp.local:8080")
        );

        let win_per_scheme = "\
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    http=http.corp.local:8080;https=https.corp.local:8443
";
        assert_eq!(
            parse_windows_reg_https_proxy(win_per_scheme).as_deref(),
            Some("https.corp.local:8443")
        );

        let win_disabled = "\
    ProxyEnable    REG_DWORD    0x0
    ProxyServer    REG_SZ    proxy.corp.local:8080
";
        assert_eq!(parse_windows_reg_https_proxy(win_disabled), None);

        let win_http_only = "\
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    http=http.corp.local:8080
";
        assert_eq!(parse_windows_reg_https_proxy(win_http_only), None);
    }

    #[tokio::test]
    async fn direct_client_blocks_private_dns_before_connect_while_proxy_tunnels_https() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        // 1. Direct connection (no proxy): `ProxyAwarePublicResolver` blocks
        //    private/loopback DNS resolution before opening a TCP socket.
        let direct_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direct_port = direct_listener.local_addr().unwrap().port();
        let direct_resolver = ProxyAwarePublicResolver::with_allowed_proxy_hosts(HashSet::new());
        let direct_client = reqwest_client_builder()
            .no_proxy()
            .dns_resolver(Arc::new(direct_resolver))
            .build()
            .unwrap();
        let err = direct_client
            .head(format!("https://localhost:{direct_port}/model.gguf"))
            .send()
            .await
            .unwrap_err();
        let chain = WithCauses(&err).to_string();
        assert!(
            chain.contains("Access to localhost blocked"),
            "expected PublicOnlyResolver to block localhost on direct connection, got: {chain}"
        );

        // 2. Proxy-configured connections (both IP-literal and configured
        //    hostname resolving to loopback) must still tunnel HTTPS CONNECT
        //    through the proxy.
        for (proxy_host, allowed_hosts) in [
            ("127.0.0.1", HashSet::new()),
            ("localhost", HashSet::from(["localhost".to_string()])),
        ] {
            let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let proxy_port = proxy_listener.local_addr().unwrap().port();
            let proxy_task = tokio::spawn(async move {
                let (mut socket, _) = proxy_listener.accept().await.unwrap();
                let mut buf = [0u8; 512];
                let n = socket.read(&mut buf).await.unwrap();
                let _ = socket
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    .await;
                String::from_utf8_lossy(buf.get(..n).unwrap_or_default()).into_owned()
            });

            let proxy_url = format!("http://{proxy_host}:{proxy_port}");
            let proxy = reqwest::Proxy::https(proxy_url).unwrap();
            let proxied_resolver =
                ProxyAwarePublicResolver::with_allowed_proxy_hosts(allowed_hosts);
            let proxied_client = reqwest_client_builder()
                .no_proxy()
                .proxy(proxy)
                .dns_resolver(Arc::new(proxied_resolver))
                .build()
                .unwrap();
            let _ = proxied_client
                .head("https://huggingface.co/org/model/resolve/main/model.gguf")
                .send()
                .await;

            let seen = tokio::time::timeout(std::time::Duration::from_secs(5), proxy_task)
                .await
                .expect("proxy should receive CONNECT tunnel request")
                .unwrap();
            assert!(
                seen.starts_with("CONNECT huggingface.co:443 HTTP/1.1"),
                "expected HTTPS CONNECT tunnel via {proxy_host} proxy, got: {seen:?}"
            );
        }
    }
}
