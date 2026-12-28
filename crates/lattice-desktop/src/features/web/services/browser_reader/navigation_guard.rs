//! Navigation, redirect, and subresource SSRF guards for the hidden browser
//! page reader.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use lattice_core::shared::error::{AppError, Result};
use lattice_core::shared::http::public_only::is_blocked_ip;
use url::{Host, Url};

/// Maximum cross-origin redirects verified and followed during a single
/// browser read. Matches `lattice_web::services::web::address_guard::MAX_REDIRECTS`
/// (and reqwest's default HTTP redirect policy) to guard against redirect loops
/// and repeated DNS resolution abuse.
pub(crate) const MAX_REDIRECTS: usize = 10;

/// Canonical `(scheme, normalized_host, port)` tuple identifying an `http`/`https`
/// origin whose DNS resolution has already been verified for the current read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct OriginKey {
    scheme: String,
    host: String,
    port: u16,
}

impl OriginKey {
    pub(crate) fn from_url(url: &Url) -> Option<Self> {
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let host = match url.host()? {
            Host::Domain(domain) => domain.trim_end_matches('.').to_ascii_lowercase(),
            Host::Ipv4(ip) => ip.to_string(),
            Host::Ipv6(ip) => ip.to_string(),
        };
        let port = url.port_or_known_default()?;
        Some(Self {
            scheme: url.scheme().to_ascii_lowercase(),
            host,
            port,
        })
    }
}

/// Non-blocking decision made on the WebView thread inside `on_navigation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NavigationDecision {
    /// Allow immediately: either a non-network in-page document (`about:`,
    /// `data:`, `blob:`) or an `http`/`https` URL whose origin has already
    /// passed async DNS verification for this read.
    Allow,
    /// Refuse immediately because the URL fails lexical public-web checks.
    Deny(String),
    /// Cancel this navigation immediately on the WebView thread and hand the
    /// URL to the async Tokio poll loop for DNS-level SSRF verification before
    /// navigating to it.
    VerifyRedirect(Url),
}

/// Pure, non-blocking navigation decision used by `on_navigation`.
pub(crate) fn decide_navigation(
    next: &Url,
    verified_origins: &HashSet<OriginKey>,
) -> NavigationDecision {
    if !navigation_allowed(next) {
        return NavigationDecision::Deny(format!("not a public web address: {next}"));
    }
    if !matches!(next.scheme(), "http" | "https") {
        return NavigationDecision::Allow;
    }
    let Some(origin) = OriginKey::from_url(next) else {
        return NavigationDecision::Deny(format!("missing host or port: {next}"));
    };
    if verified_origins.contains(&origin) {
        NavigationDecision::Allow
    } else {
        NavigationDecision::VerifyRedirect(next.clone())
    }
}

/// Tracks verified origins and redirect hops for a single browser read.
///
/// `verified_origins` is shared with the WebView's `on_navigation` callback so
/// that once the Tokio poll loop resolves and approves a host, the subsequent
/// `window.navigate(candidate)` passes `on_navigation` without blocking.
pub(crate) struct RedirectState {
    verified_origins: Arc<Mutex<HashSet<OriginKey>>>,
    hops: usize,
    last_navigated: Option<Url>,
}

impl RedirectState {
    pub(crate) fn new(initial_target: &Url) -> Self {
        let mut origins = HashSet::new();
        if let Some(origin) = OriginKey::from_url(initial_target) {
            origins.insert(origin);
        }
        Self {
            verified_origins: Arc::new(Mutex::new(origins)),
            hops: 0,
            last_navigated: None,
        }
    }

    pub(crate) fn verified_origins(&self) -> Arc<Mutex<HashSet<OriginKey>>> {
        Arc::clone(&self.verified_origins)
    }

    /// Evaluates one intercepted redirect URL asynchronously using `resolve`
    /// for DNS-level SSRF validation and `navigate` to resume the WebView load
    /// once approved.
    pub(crate) async fn handle_candidate<Resolve, ResolveFut, Navigate>(
        &mut self,
        candidate: Url,
        resolve: Resolve,
        navigate: Navigate,
    ) -> Result<()>
    where
        Resolve: FnOnce(String) -> ResolveFut,
        ResolveFut: std::future::Future<Output = Result<()>>,
        Navigate: FnOnce(Url) -> Result<()>,
    {
        if self.last_navigated.as_ref() == Some(&candidate) {
            return Ok(());
        }
        if !navigation_allowed(&candidate) {
            return Err(AppError::Security(format!(
                "redirect refused (not a public web address): {candidate}"
            )));
        }
        let origin = OriginKey::from_url(&candidate).ok_or_else(|| {
            AppError::Security(format!(
                "redirect refused (not a public web address): {candidate}"
            ))
        })?;
        if self.hops >= MAX_REDIRECTS {
            return Err(AppError::Security(format!(
                "too many redirects (over {MAX_REDIRECTS})"
            )));
        }
        let already_verified = self
            .verified_origins
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&origin);
        if !already_verified {
            resolve(candidate.as_str().to_string()).await.map_err(|e| {
                AppError::Security(format!("redirect refused (not a public web address): {e}"))
            })?;
            self.verified_origins
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(origin);
        }
        self.hops += 1;
        self.last_navigated = Some(candidate.clone());
        navigate(candidate)
    }
}

/// Whether the reader window may go to `url`: the public web only.
///
/// Fast lexical filter run on every navigation before any network connection.
/// `http`/`https` hosts that pass this check are further verified via async DNS
/// resolution (the initial target before opening the window, every unverified
/// redirect origin via [`decide_navigation`] and [`RedirectState`], and the
/// final landed URL) so the WebView thread never blocks on DNS while private or
/// loopback targets remain unreachable.
pub(crate) fn navigation_allowed(url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => {}
        // In-page documents — blank and srcdoc frames, generated content.
        // They never touch a network, and challenge pages are built from them.
        "about" | "data" | "blob" => return true,
        _ => return false,
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        // The same ranges the HTTP client refuses.
        Some(Host::Ipv4(ip)) => !is_blocked_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => !(ip.to_ipv4_mapped().is_some() || is_blocked_ip(IpAddr::V6(ip))),
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            let local = domain == "localhost"
                || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|suffix| domain.ends_with(suffix));
            !local && domain.contains('.')
        }
        None => false,
    }
}

/// Injected into every frame before any page script executes to block JS
/// subresource requests (`fetch`, `XMLHttpRequest`, `WebSocket`, `EventSource`,
/// `navigator.sendBeacon`) and popups (`window.open`) aimed at loopback,
/// private/LAN, link-local metadata, or non-web targets.
pub(crate) const SUBRESOURCE_GUARD_SCRIPT: &str = r#"
(() => {
  const isPrivateV4 = (h) => {
    const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(h);
    if (!m) return false;
    const a = +m[1], b = +m[2], c = +m[3], d = +m[4];
    if (a > 255 || b > 255 || c > 255 || d > 255) return true;
    return a === 0 || a === 10 || a === 127 || a >= 224 ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 100 && (b & 0xc0) === 64) ||
      (a === 198 && (b & 0xfe) === 18);
  };
  const isPrivateV6 = (h) => {
    const bare = h.replace(/^\[|\]$/g, '').toLowerCase();
    if (!bare.includes(':')) return false;
    return bare === '::' || bare === '::1' ||
      /^0*:0*:0*:0*:0*:0*:/.test(bare) ||
      bare.includes('::ffff:') ||
      /^(fc|fd|fe[89ab]|fe[cdef]|ff)/.test(bare) ||
      bare.startsWith('64:ff9b:') ||
      bare.startsWith('2002:');
  };
  const isBlocked = (raw, allowWs, allowData) => {
    try {
      const base = (typeof location !== 'undefined' && location.href && /^https?:/.test(location.href))
        ? location.href : 'https://example.invalid/';
      const u = new URL(String(raw), base);
      const p = u.protocol.toLowerCase();
      if (allowData && (p === 'data:' || p === 'blob:')) return false;
      const okProto = p === 'http:' || p === 'https:' || (allowWs && (p === 'ws:' || p === 'wss:'));
      if (!okProto) return true;
      const h = (u.hostname || '').replace(/\.+$/, '').toLowerCase();
      if (!h || h === 'localhost' ||
          ['.localhost', '.local', '.internal', '.lan', '.home.arpa'].some((s) => h.endsWith(s))) {
        return true;
      }
      if (isPrivateV6(h) || isPrivateV4(h)) return true;
      if (!h.includes(':') && !h.includes('.')) return true;
      return false;
    } catch (_) {
      return true;
    }
  };
  try {
    if (typeof window.fetch === 'function') {
      const origFetch = window.fetch.bind(window);
      window.fetch = (input, init) => {
        const u = (typeof input === 'string' || input instanceof URL) ? input : (input && input.url);
        if (isBlocked(u, false, true)) return Promise.reject(new TypeError('Blocked non-public URL'));
        return origFetch(input, init);
      };
    }
    if (typeof XMLHttpRequest === 'function' && XMLHttpRequest.prototype) {
      const origOpen = XMLHttpRequest.prototype.open;
      XMLHttpRequest.prototype.open = function(method, url, ...rest) {
        if (isBlocked(url, false, true)) throw new TypeError('Blocked non-public URL');
        return origOpen.call(this, method, url, ...rest);
      };
    }
    if (typeof window.WebSocket === 'function') {
      const OrigWS = window.WebSocket;
      class GuardedWebSocket extends OrigWS {
        constructor(url, protocols) {
          if (isBlocked(url, true, false)) throw new TypeError('Blocked non-public WebSocket URL');
          if (protocols !== undefined) { super(url, protocols); } else { super(url); }
        }
      }
      window.WebSocket = GuardedWebSocket;
    }
    if (typeof window.EventSource === 'function') {
      const OrigES = window.EventSource;
      class GuardedEventSource extends OrigES {
        constructor(url, init) {
          if (isBlocked(url, false, false)) throw new TypeError('Blocked non-public EventSource URL');
          if (init !== undefined) { super(url, init); } else { super(url); }
        }
      }
      window.EventSource = GuardedEventSource;
    }
    if (typeof navigator !== 'undefined' && typeof navigator.sendBeacon === 'function') {
      const origBeacon = navigator.sendBeacon.bind(navigator);
      navigator.sendBeacon = (url, data) => {
        if (isBlocked(url, false, false)) return false;
        return origBeacon(url, data);
      };
    }
    window.open = () => null;
  } catch (_) {}
})();
"#;
