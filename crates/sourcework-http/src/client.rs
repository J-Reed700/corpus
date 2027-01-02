use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[cfg(test)]
use reqwest::Certificate;
use reqwest::{Client, ClientBuilder};
use rustls::{ClientConfig, RootCertStore};

/// How long a connection may go silent before it is probed.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// How long an HTTP/2 PING may go unanswered before the connection is dropped.
const KEEPALIVE_ANSWER: Duration = Duration::from_secs(20);

/// Process-wide cached native roots and prebuilt rustls TLS configuration.
///
/// Reading macOS/Windows system certificates and parsing DER roots into a
/// `RootCertStore` + `WebPkiServerVerifier` costs ~100ms per build. Caching the
/// prebuilt `Arc<rustls::ClientConfig>` once per process lets every service
/// reuse the already-verified root store and crypto provider (cloning
/// `ClientConfig` only bumps internal `Arc` refcounts), while preserving full
/// `ClientBuilder` flexibility for custom DNS resolvers and cookie jars.
struct CachedNativeTls {
    #[cfg(test)]
    certs: Vec<Certificate>,
    tls_config: Option<Arc<ClientConfig>>,
}

fn cached_native_tls() -> &'static CachedNativeTls {
    // global-state: which certificates the machine trusts is invariant for the
    // lifetime of the process, so reading them and building the rustls verifier
    // once is shared safely across every HTTP client.
    static NATIVE_TLS: OnceLock<CachedNativeTls> = OnceLock::new();
    NATIVE_TLS.get_or_init(load_native_tls)
}

fn load_native_tls() -> CachedNativeTls {
    let found = rustls_native_certs::load_native_certs();
    for error in &found.errors {
        tracing::warn!(%error, "Could not read some of the certificates this machine trusts");
    }
    // System stores hold a few certificates that rustls rejects. Filter them
    // into a single verified `RootCertStore` once so both the prebuilt
    // `ClientConfig` and `trusted_roots()` share the exact accepted set.
    let mut root_store = RootCertStore::empty();
    #[cfg(test)]
    let mut certs = Vec::with_capacity(found.certs.len());
    for root in found.certs {
        #[cfg(test)]
        if root_store.add(root.clone()).is_ok() {
            if let Ok(cert) = Certificate::from_der(&root) {
                certs.push(cert);
            }
        }
        #[cfg(not(test))]
        let _ = root_store.add(root);
    }

    let tls_config = if root_store.is_empty() {
        None
    } else {
        build_rustls_client_config(root_store)
    };
    CachedNativeTls {
        #[cfg(test)]
        certs,
        tls_config,
    }
}

fn build_rustls_client_config(root_store: RootCertStore) -> Option<Arc<ClientConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = match ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
    {
        Ok(builder) => builder
            .with_root_certificates(root_store)
            .with_no_client_auth(),
        Err(error) => {
            tracing::warn!(%error, "Failed to construct prebuilt rustls ClientConfig; falling back to reqwest defaults");
            return None;
        }
    };
    // Advertise HTTP/2 and HTTP/1.1 via ALPN to match reqwest's default TLS
    // negotiation when `http2` is enabled.
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Some(Arc::new(config))
}

/// Returns the process-wide prebuilt [`rustls::ClientConfig`] carrying the
/// machine's trusted native root certificates, or `None` if the OS returned no
/// usable certificates.
pub fn shared_tls_config() -> Option<Arc<ClientConfig>> {
    cached_native_tls().tls_config.clone()
}

/// Base builder shared by public and loopback clients.
fn base_client_builder() -> ClientBuilder {
    // Chosen explicitly: other crates switch on reqwest's native-tls, and with
    // both compiled in reqwest picks native-tls — Secure Transport on macOS,
    // which cannot speak TLS 1.3 or HTTP/2. See the note in Cargo.toml.
    let builder = Client::builder()
        // A connection that dies mid-response (a dropped network, a laptop
        // that slept) otherwise holds its request forever: a non-streamed
        // answer has no read deadline unless the caller set a budget. TCP
        // keepalive notices a dead peer under HTTP/1.1, PINGs under HTTP/2.
        .tcp_keepalive(KEEPALIVE)
        .http2_keep_alive_interval(KEEPALIVE)
        .http2_keep_alive_timeout(KEEPALIVE_ANSWER)
        .http2_keep_alive_while_idle(true);

    if let Some(tls) = shared_tls_config() {
        builder.use_preconfigured_tls((*tls).clone())
    } else {
        builder.use_rustls_tls()
    }
}

/// The builder for every request to a remote server: prebuilt rustls TLS,
/// keepalive, and the system proxy unless `SOURCEWORK_DISABLE_SYSTEM_PROXY` is
/// set.
///
/// Use this when a caller needs custom per-client policy (such as an SSRF DNS
/// resolver, cookie jar, custom redirect policy, or custom default headers);
/// callers with standard settings should prefer [`shared_client`] to share the
/// underlying HTTP/2 and TLS connection pool.
pub fn reqwest_client_builder() -> ClientBuilder {
    let mut builder = base_client_builder();
    if should_disable_system_proxy() {
        builder = builder.no_proxy();
    }
    builder
}

/// The builder for a server on this machine, which no proxy ever reaches.
///
/// Callers with standard loopback settings should prefer
/// [`shared_loopback_client`] to reuse the shared connection pool.
pub fn loopback_client_builder() -> ClientBuilder {
    base_client_builder().no_proxy()
}

/// Returns a clone of the process-wide shared HTTP client pool for remote
/// requests (respecting `SOURCEWORK_DISABLE_SYSTEM_PROXY`).
///
/// `reqwest::Client` is `Arc`-backed, so cloning shares TCP/HTTP2 connections
/// and TLS session tickets across services with near-zero startup cost.
pub fn shared_client() -> Result<Client, reqwest::Error> {
    if should_disable_system_proxy() {
        return shared_loopback_client();
    }
    // global-state: process-wide shared connection pool for remote HTTP requests.
    static PUBLIC_CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = PUBLIC_CLIENT.get() {
        return Ok(client.clone());
    }
    let built = base_client_builder().build()?;
    Ok(PUBLIC_CLIENT.get_or_init(|| built).clone())
}

/// Returns a clone of the process-wide shared `no_proxy` HTTP client pool for
/// loopback services (local `llama-server`, OCR sidecars, local Hub).
pub fn shared_loopback_client() -> Result<Client, reqwest::Error> {
    // global-state: process-wide shared `no_proxy` connection pool for loopback services.
    static LOOPBACK_CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = LOOPBACK_CLIENT.get() {
        return Ok(client.clone());
    }
    let built = loopback_client_builder().build()?;
    Ok(LOOPBACK_CLIENT.get_or_init(|| built).clone())
}

/// The certificates this machine trusts, read once and shared by every client.
///
/// `None` when there are none to share: reqwest then looks for itself.
#[cfg(test)]
fn trusted_roots() -> Option<&'static [Certificate]> {
    let certs = &cached_native_tls().certs;
    (!certs.is_empty()).then_some(certs.as_slice())
}

/// Whether the user asked, with `SOURCEWORK_DISABLE_SYSTEM_PROXY`, for requests to
/// go out directly even where a proxy is set up.
pub fn should_disable_system_proxy() -> bool {
    sourcework_core::shared::environment::var("SOURCEWORK_DISABLE_SYSTEM_PROXY")
        .map(|value| value != "0" && !value.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
