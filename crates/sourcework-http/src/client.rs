use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{Certificate, ClientBuilder};
use rustls::RootCertStore;

/// How long a connection may go silent before it is probed.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// How long an HTTP/2 PING may go unanswered before the connection is dropped.
const KEEPALIVE_ANSWER: Duration = Duration::from_secs(20);

/// The builder for every request to a remote server: rustls, keepalive, and
/// the system proxy unless `SOURCEWORK_DISABLE_SYSTEM_PROXY` is set.
pub fn reqwest_client_builder() -> ClientBuilder {
    // Chosen explicitly: other crates switch on reqwest's native-tls, and with
    // both compiled in reqwest picks native-tls — Secure Transport on macOS,
    // which cannot speak TLS 1.3 or HTTP/2. See the note in Cargo.toml.
    let mut builder = reqwest::Client::builder()
        .use_rustls_tls()
        // A connection that dies mid-response (a dropped network, a laptop
        // that slept) otherwise holds its request forever: a non-streamed
        // answer has no read deadline unless the caller set a budget. TCP
        // keepalive notices a dead peer under HTTP/1.1, PINGs under HTTP/2.
        .tcp_keepalive(KEEPALIVE)
        .http2_keep_alive_interval(KEEPALIVE)
        .http2_keep_alive_timeout(KEEPALIVE_ANSWER)
        .http2_keep_alive_while_idle(true);
    if let Some(roots) = trusted_roots() {
        builder = roots.iter().cloned().fold(
            builder.tls_built_in_native_certs(false),
            ClientBuilder::add_root_certificate,
        );
    }
    if should_disable_system_proxy() {
        builder = builder.no_proxy();
    }
    builder
}

/// The builder for a server on this machine, which no proxy ever reaches.
pub fn loopback_client_builder() -> ClientBuilder {
    reqwest_client_builder().no_proxy()
}

/// The certificates this machine trusts, read once and shared by every client.
///
/// Left to itself, reqwest reads them again for each client. macOS is asked
/// about every certificate in turn, which takes over 100 ms, and starting the
/// app builds more than a dozen clients. A certificate trusted or distrusted
/// while the app runs counts from its next start.
///
/// `None` when there are none to share: reqwest then looks for itself.
fn trusted_roots() -> Option<&'static [Certificate]> {
    // global-state: which certificates the machine trusts is the same for every
    // client in the process.
    static ROOTS: OnceLock<Vec<Certificate>> = OnceLock::new();

    // Read inside, so clients made at the same moment wait for one reading.
    let roots = ROOTS.get_or_init(read_trusted_roots);
    (!roots.is_empty()).then_some(roots.as_slice())
}

fn read_trusted_roots() -> Vec<Certificate> {
    let found = rustls_native_certs::load_native_certs();
    for error in &found.errors {
        tracing::warn!(%error, "Could not read some of the certificates this machine trusts");
    }
    // System stores hold a few that rustls can't use. reqwest skips those in
    // the list it reads, but refuses to build a client that is given one.
    let mut accepted = RootCertStore::empty();
    found
        .certs
        .into_iter()
        .filter(|root| accepted.add(root.clone()).is_ok())
        .filter_map(|root| Certificate::from_der(&root).ok())
        .collect()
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
