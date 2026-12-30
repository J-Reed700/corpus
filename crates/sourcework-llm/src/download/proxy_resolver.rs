//! DNS for model downloads: public addresses only, except the machine's proxy.
//!
//! A download may not reach this machine or its network, whatever a name or a
//! redirect resolves to (CWE-918), so [`PublicOnlyResolver`] answers for every
//! host. The proxy the user set up is the exception: its name often resolves to
//! a private address, and downloads only get out through it.

use http::Uri;
use hyper_util::client::proxy::matcher::Matcher;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use sourcework_core::shared::http::{public_only::PublicOnlyResolver, should_disable_system_proxy};
use std::net::SocketAddr;

pub(super) struct ProxyAwarePublicResolver {
    /// A proxy given as an address is never looked up, so only a name matters.
    proxy_host: Option<String>,
}

impl ProxyAwarePublicResolver {
    /// Lets through the proxy that a client from `reqwest_client_builder`
    /// follows: reqwest finds it with this same [`Matcher`].
    pub(super) fn from_system() -> Self {
        let matcher = (!should_disable_system_proxy()).then(Matcher::from_system);
        Self::for_proxy(matcher.as_ref().and_then(https_proxy_host))
    }

    fn for_proxy(proxy_host: Option<String>) -> Self {
        Self { proxy_host }
    }
}

/// The host of the proxy that `https://` requests go through.
fn https_proxy_host(matcher: &Matcher) -> Option<String> {
    // Stands for any download: no list of hosts to reach directly names it.
    let download = Uri::from_static("https://download.invalid/");
    let proxy = matcher.intercept(&download)?;
    proxy.uri().host().map(comparable)
}

fn comparable(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

impl Resolve for ProxyAwarePublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = comparable(name.as_str());
        if self.proxy_host.as_ref() != Some(&host) {
            return PublicOnlyResolver.resolve(name);
        }
        Box::pin(async move {
            // The connector sets the port itself; 0 is a placeholder.
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| format!("Failed to resolve proxy hostname {host}: {e}"))?
                .collect();
            if addrs.is_empty() {
                return Err(format!("No IP addresses resolved for proxy hostname: {host}").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::shared::error::WithCauses;
    use sourcework_core::shared::http::reqwest_client_builder;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn resolver(proxy_host: Option<&str>) -> ProxyAwarePublicResolver {
        ProxyAwarePublicResolver::for_proxy(proxy_host.map(comparable))
    }

    async fn addresses(resolver: &ProxyAwarePublicResolver, host: &str) -> Option<Vec<SocketAddr>> {
        let found = resolver.resolve(host.parse().unwrap()).await.ok()?;
        Some(found.collect())
    }

    #[tokio::test]
    async fn only_the_proxys_own_name_may_resolve_to_a_private_address() {
        let direct = resolver(None);
        for blocked in ["localhost", "LOCALHOST.", "sub.localhost"] {
            assert_eq!(addresses(&direct, blocked).await, None, "{blocked}");
        }

        let through_proxy = resolver(Some("LocalHost."));
        for proxy in ["localhost", "LOCALHOST."] {
            let found = addresses(&through_proxy, proxy).await;
            assert!(found.is_some_and(|found| !found.is_empty()), "{proxy}");
        }
        assert_eq!(addresses(&through_proxy, "sub.localhost").await, None);
    }

    #[test]
    fn the_exempt_host_is_the_one_https_requests_go_through() {
        let builder = Matcher::builder;
        let fallback = || builder().all("socks5://fallback.corp.local:1080");
        for (configured, expected) in [
            (builder(), None),
            (
                builder().https("http://user:pass@PROXY.CORP.LOCAL.:8080"),
                Some("proxy.corp.local"),
            ),
            (
                builder().https("proxy.internal:3128"),
                Some("proxy.internal"),
            ),
            (fallback(), Some("fallback.corp.local")),
            (fallback().https("http://10.0.0.1:8080"), Some("10.0.0.1")),
            (builder().http("http://plain.corp.local:8080"), None),
            (builder().https("ftp://proxy.corp.local:21"), None),
            (fallback().no("*"), None),
            (fallback().no("huggingface.co"), Some("fallback.corp.local")),
        ] {
            let matcher = configured.build();
            assert_eq!(
                https_proxy_host(&matcher).as_deref(),
                expected,
                "{matcher:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_direct_download_never_connects_to_a_private_name() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = reqwest_client_builder()
            .no_proxy()
            .dns_resolver(Arc::new(resolver(None)))
            .build()
            .unwrap();

        let error = client
            .head(format!("https://localhost:{port}/model.gguf"))
            .send()
            .await
            .unwrap_err();

        let reported = WithCauses(&error).to_string();
        assert!(
            reported.contains("Access to localhost blocked"),
            "{reported}"
        );
    }

    #[tokio::test]
    async fn a_download_goes_out_through_a_proxy_on_a_private_address() {
        for (proxy_host, named) in [("127.0.0.1", None), ("localhost", Some("localhost"))] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let first_request = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = [0u8; 512];
                let read = socket.read(&mut buffer).await.unwrap();
                let _ = socket
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    .await;
                String::from_utf8_lossy(&buffer[..read]).into_owned()
            });
            let proxy = reqwest::Proxy::https(format!("http://{proxy_host}:{port}")).unwrap();
            let client = reqwest_client_builder()
                .no_proxy()
                .proxy(proxy)
                .dns_resolver(Arc::new(resolver(named)))
                .build()
                .unwrap();

            let _ = client
                .head("https://huggingface.co/org/model/resolve/main/model.gguf")
                .send()
                .await;

            let seen = tokio::time::timeout(std::time::Duration::from_secs(5), first_request)
                .await
                .expect("the proxy must be asked")
                .unwrap();
            assert!(
                seen.starts_with("CONNECT huggingface.co:443 HTTP/1.1"),
                "{proxy_host}: {seen:?}"
            );
        }
    }
}
