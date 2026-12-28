use async_trait::async_trait;
use lattice_core::domain::download::DownloadError;
use lattice_core::shared::error::WithCauses;
use lattice_core::shared::fs::plainly_spelled;
use lattice_core::shared::http::public_only::{is_blocked_ip, PublicOnlyResolver};
use lattice_core::shared::http::{may_forward_authorization, reqwest_client_builder};
use reqwest::{header, Client, StatusCode};
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use sysinfo::Disks;
use tracing::{debug, error, info, warn};
use url::Url;

mod transfer;

/// Minimum reasonable file size for ML model files (10 KB)
/// Content-Length below this threshold is likely a redirect/error page
const MIN_VALID_MODEL_SIZE: u64 = 10 * 1024; // 10 KB

/// Total time allowed for each request that only sizes a file. The transfer
/// itself has no total timeout so a large file can stream for hours, but a
/// server that accepts a HEAD and never answers must not hold a start call.
const SIZE_PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Redirects followed before giving up. A host answers with one or two, so a
/// chain this long is a loop; `reqwest` ends its own at the same count.
const MAX_REDIRECTS: usize = 10;

/// HTTP status codes that are typically transient and safe to retry.
const RETRYABLE_HTTP_STATUSES: [u16; 8] = [408, 409, 425, 429, 500, 502, 503, 504];

/// Validates that a model download URL uses `https://` and does not target
/// loopback, link-local, private, or reserved IP addresses (CWE-918).
pub(super) fn validate_download_url(url: &Url) -> Result<(), DownloadError> {
    if url.scheme() != "https" {
        return Err(DownloadError::InvalidUrl(format!(
            "Model download URL must use https:// (got '{}://')",
            url.scheme()
        )));
    }
    let Some(host) = url.host() else {
        return Err(DownloadError::InvalidUrl(
            "Model download URL is missing a host".to_string(),
        ));
    };
    match host {
        url::Host::Ipv4(ip) if is_blocked_ip(IpAddr::V4(ip)) => {
            return Err(DownloadError::InvalidUrl(format!(
                "Model download URL targets blocked IP address {ip}"
            )));
        }
        url::Host::Ipv6(ip) if is_blocked_ip(IpAddr::V6(ip)) => {
            return Err(DownloadError::InvalidUrl(format!(
                "Model download URL targets blocked IP address {ip}"
            )));
        }
        url::Host::Domain(domain) => {
            let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
            if normalized == "localhost" || normalized.ends_with(".localhost") {
                return Err(DownloadError::InvalidUrl(format!(
                    "Model download URL targets blocked host '{domain}'"
                )));
            }
            if let Ok(ip) = normalized.parse::<IpAddr>() {
                if is_blocked_ip(ip) {
                    return Err(DownloadError::InvalidUrl(format!(
                        "Model download URL targets blocked IP address {ip}"
                    )));
                }
            }
        }
        url::Host::Ipv4(_) | url::Host::Ipv6(_) => {}
    }
    Ok(())
}

pub(super) fn resolve_redirect_location(
    request_url: &str,
    location: &str,
) -> Result<String, DownloadError> {
    let base =
        Url::parse(request_url).map_err(|error| DownloadError::InvalidUrl(error.to_string()))?;
    let target = base.join(location).map_err(|error| {
        DownloadError::InvalidResponse(format!("Invalid redirect URL: {error}"))
    })?;
    validate_download_url(&target)?;
    Ok(target.to_string())
}

fn checked_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        if let Err(err) = validate_download_url(attempt.url()) {
            return attempt.error(err);
        }
        attempt.follow()
    })
}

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
                let parsed = if let Some(hex) = val
                    .strip_prefix("0x")
                    .or_else(|| val.strip_prefix("0X"))
                {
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
fn os_https_proxy() -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_macos_scutil_https_proxy(&stdout)
}

#[cfg(windows)]
fn os_https_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_windows_reg_https_proxy(&stdout)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_https_proxy() -> Option<String> {
    None
}

fn configured_https_proxy_hosts_from(
    get_env: impl Fn(&str) -> Option<String>,
    os_https_proxy: impl FnOnce() -> Option<String>,
) -> HashSet<String> {
    let mut hosts = HashSet::new();

    // Match `reqwest_client_builder()` (which calls `.no_proxy()` when
    // `LATTICE_DISABLE_SYSTEM_PROXY` is truthy) and `hyper-util`'s CGI guard
    // (`REQUEST_METHOD` disables env/system proxies).
    if system_proxy_disabled(&get_env) || get_env("REQUEST_METHOD").is_some() {
        return hosts;
    }

    // Mirror `hyper-util`'s `Matcher::from_system()` precedence for `https://`:
    // `HTTPS_PROXY`/`https_proxy`, falling back to OS proxy when empty, then
    // `ALL_PROXY`/`all_proxy`.
    let mut https_raw = first_env(&get_env, &["HTTPS_PROXY", "https_proxy"]);
    if https_raw.is_empty() {
        if let Some(os_raw) = os_https_proxy() {
            https_raw = os_raw;
        }
    }
    let all_raw = first_env(&get_env, &["ALL_PROXY", "all_proxy"]);

    if let Some(ProxyEndpoint::Domain(host)) =
        parse_proxy_endpoint(&https_raw).or_else(|| parse_proxy_endpoint(&all_raw))
    {
        hosts.insert(host);
    }

    hosts
}

/// DNS resolver for model downloads that enforces [`PublicOnlyResolver`] on all
/// direct connections and redirects while allowing explicitly configured
/// system/environment proxy hostnames (which frequently resolve to RFC1918 or
/// loopback addresses) to resolve normally.
///
/// Note: IP-literal proxies (e.g. `http://10.0.0.1:8080` or
/// `http://127.0.0.1:7890`) bypass `reqwest`'s DNS resolver inside `hyper-util`,
/// so only proxy *hostnames* need an explicit exemption here.
struct ProxyAwarePublicResolver {
    allowed_proxy_hosts: HashSet<String>,
}

impl ProxyAwarePublicResolver {
    fn from_system() -> Self {
        let hosts = configured_https_proxy_hosts_from(
            |name| std::env::var(name).ok(),
            os_https_proxy,
        );
        Self::with_allowed_proxy_hosts(hosts)
    }

    fn with_allowed_proxy_hosts(allowed_proxy_hosts: HashSet<String>) -> Self {
        Self {
            allowed_proxy_hosts,
        }
    }
}

impl reqwest::dns::Resolve for ProxyAwarePublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        if self.allowed_proxy_hosts.contains(&host) {
            return Box::pin(async move {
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
                Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
            });
        }
        <PublicOnlyResolver as reqwest::dns::Resolve>::resolve(&PublicOnlyResolver, name)
    }
}

/// Parses an RFC 9110 §14.4 `Content-Range: bytes <start>-<end>/<total|*>` header.
pub(super) fn parse_content_range(headers: &header::HeaderMap) -> Option<(u64, u64, Option<u64>)> {
    let value = headers.get(header::CONTENT_RANGE)?.to_str().ok()?.trim();
    let (unit, rest) = value.split_once(char::is_whitespace)?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (span, total_str) = rest.trim_start().split_once('/')?;
    let (start_str, end_str) = span.split_once('-')?;
    let start = start_str.trim().parse::<u64>().ok()?;
    let end = end_str.trim().parse::<u64>().ok()?;
    if start > end {
        return None;
    }
    let total_str = total_str.trim();
    let total = if total_str == "*" {
        None
    } else {
        let total = total_str.parse::<u64>().ok()?;
        if end >= total {
            return None;
        }
        Some(total)
    };
    Some((start, end, total))
}

/// The file's size from the `Content-Range: bytes */<total>` header a 416 answer
/// carries (RFC 9110 §15.5.17).
fn parse_unsatisfied_range_total(headers: &header::HeaderMap) -> Option<u64> {
    let value = headers.get(header::CONTENT_RANGE)?.to_str().ok()?.trim();
    let (unit, rest) = value.split_once(char::is_whitespace)?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    rest.trim().strip_prefix("*/")?.trim().parse().ok()
}

pub type ProgressCallback = Arc<dyn Fn(u64, f64) + Send + Sync>;

#[derive(Clone)]
pub struct DownloadOptions {
    pub url: String,
    pub destination: PathBuf,
    pub resume_from: Option<u64>,
    pub progress_callback: Option<ProgressCallback>,
    pub auth_token: Option<String>,
    /// The size the session already knows (from the caller or the prepare-time
    /// HEAD). It wins over the transfer-time HEAD's size, which can be absent:
    /// without it a complete `.part` would be sent `Range: bytes=<total>-`,
    /// which the server answers with a 416 that is never retried.
    pub known_total: Option<u64>,
}

#[async_trait]
pub trait DownloadEngine: Send + Sync {
    async fn download(&self, options: DownloadOptions) -> Result<DownloadResult, DownloadError>;

    async fn get_file_size(
        &self,
        url: &str,
        auth_token: Option<&str>,
    ) -> Result<(Option<u64>, String), DownloadError>;

    async fn supports_resume(&self, url: &str) -> Result<bool, DownloadError>;
}

#[derive(Debug)]
pub struct DownloadResult {
    pub bytes_downloaded: u64,
    pub total_bytes: Option<u64>,
    pub sha256_checksum: String,
    pub elapsed: Duration,
}

pub struct HttpDownloadEngine {
    client: Client,
    no_redirect_client: Client,
    enforce_public_https: bool,
    chunk_size: usize,
    progress_interval: Duration,
}

impl HttpDownloadEngine {
    pub fn new() -> Result<Self, DownloadError> {
        // No total request timeout so very large files can stream for hours.
        // Preserves system-proxy support while attaching `ProxyAwarePublicResolver`:
        // direct connections and redirects enforce `PublicOnlyResolver` (blocking
        // loopback, private, link-local, and reserved DNS results / rebinding,
        // CWE-918), while explicitly configured system/environment proxy hostnames
        // may still resolve to private addresses. Every hop must also be `https://`
        // to a host that is not an internal IP or `localhost` (`validate_download_url`).
        let dns_resolver = Arc::new(ProxyAwarePublicResolver::from_system());

        let client = reqwest_client_builder()
            .connect_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(60))
            .dns_resolver(Arc::clone(&dns_resolver))
            .redirect(checked_redirect_policy())
            .build()
            .map_err(|e| {
                DownloadError::NetworkError(format!(
                    "Failed to create HTTP client: {}",
                    WithCauses(&e)
                ))
            })?;

        let no_redirect_client = reqwest_client_builder()
            .connect_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(60))
            .dns_resolver(dns_resolver)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| {
                DownloadError::NetworkError(format!(
                    "Failed to create HTTP client: {}",
                    WithCauses(&e)
                ))
            })?;

        Ok(Self {
            client,
            no_redirect_client,
            enforce_public_https: true,
            chunk_size: 8192, // 8KB chunks
            // Avoid high-frequency DB/event churn during very large downloads.
            progress_interval: Duration::from_millis(500),
        })
    }

    /// Test-only constructor that disables system proxies and permits local
    /// `http://127.0.0.1` mock servers, while production
    /// `HttpDownloadEngine::new()` enforces public HTTPS destinations with
    /// `ProxyAwarePublicResolver` (blocking private DNS resolution on direct
    /// connections and redirects while still permitting configured system
    /// proxies).
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_for_local_test() -> Result<Self, DownloadError> {
        let client = reqwest_client_builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS))
            .build()
            .map_err(|e| {
                DownloadError::NetworkError(format!(
                    "Failed to create HTTP client: {}",
                    WithCauses(&e)
                ))
            })?;

        let no_redirect_client = reqwest_client_builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| {
                DownloadError::NetworkError(format!(
                    "Failed to create HTTP client: {}",
                    WithCauses(&e)
                ))
            })?;

        Ok(Self {
            client,
            no_redirect_client,
            enforce_public_https: false,
            chunk_size: 8192,
            progress_interval: Duration::from_millis(500),
        })
    }

    pub(super) fn validate_url(&self, url: &str) -> Result<(), DownloadError> {
        if self.enforce_public_https {
            let parsed =
                Url::parse(url).map_err(|error| DownloadError::InvalidUrl(error.to_string()))?;
            validate_download_url(&parsed)?;
        }
        Ok(())
    }

    pub(super) fn resolve_redirect(
        &self,
        request_url: &str,
        location: &str,
    ) -> Result<String, DownloadError> {
        if self.enforce_public_https {
            return resolve_redirect_location(request_url, location);
        }
        let base = Url::parse(request_url)
            .map_err(|error| DownloadError::InvalidUrl(error.to_string()))?;
        base.join(location)
            .map(|url| url.to_string())
            .map_err(|error| {
                DownloadError::InvalidResponse(format!("Invalid redirect URL: {error}"))
            })
    }

    pub fn with_chunk_size(mut self, size: usize) -> Self {
        self.chunk_size = size;
        self
    }

    pub fn with_progress_interval(mut self, interval: Duration) -> Self {
        self.progress_interval = interval;
        self
    }

    fn check_disk_space(destination: &Path, required_bytes: u64) -> Result<(), DownloadError> {
        let disks = Disks::new_with_refreshed_list();

        let dest_path = destination.parent().unwrap_or(destination);

        // Several mount points can prefix one path (`/` and
        // `/Volumes/External` on macOS). The most specific/longest mount is
        // the volume that actually owns the destination.
        let mount = owning_mount(dest_path, disks.iter().map(|disk| disk.mount_point()));
        if let Some(disk) =
            mount.and_then(|mount| disks.iter().find(|disk| disk.mount_point() == mount))
        {
            let available_bytes = disk.available_space();

            debug!(
                mount_point = %disk.mount_point().display(),
                available_bytes = available_bytes,
                required_bytes = required_bytes,
                "Checking disk space"
            );

            if available_bytes < required_bytes {
                error!(
                    available = available_bytes,
                    required = required_bytes,
                    deficit = required_bytes - available_bytes,
                    "Insufficient disk space"
                );
                return Err(DownloadError::InsufficientDiskSpace {
                    required: required_bytes,
                    available: available_bytes,
                });
            }

            return Ok(());
        }

        warn!(
            path = %dest_path.display(),
            "Could not determine disk for path, skipping space check"
        );
        Ok(())
    }

    fn is_retryable_error(error: &DownloadError) -> bool {
        match error {
            DownloadError::NetworkError(_) => true,
            DownloadError::HttpError { status, .. } => RETRYABLE_HTTP_STATUSES.contains(status),
            _ => false,
        }
    }

    fn resolved_resume_offset(
        resume_from: Option<u64>,
        status: StatusCode,
        content_range_start: Option<u64>,
    ) -> Result<u64, DownloadError> {
        match (resume_from, status) {
            (Some(offset), StatusCode::PARTIAL_CONTENT) => match content_range_start {
                Some(start) if start == offset => Ok(offset),
                Some(start) => Err(DownloadError::InvalidResponse(format!(
                    "Server returned Content-Range starting at byte {start}, expected {offset}"
                ))),
                None => Err(DownloadError::InvalidResponse(format!(
                    "Server returned 206 Partial Content without a valid Content-Range header (expected byte {offset})"
                ))),
            },
            (None, StatusCode::PARTIAL_CONTENT) => match content_range_start {
                Some(0) | None => Ok(0),
                Some(start) => Err(DownloadError::InvalidResponse(format!(
                    "Server returned unexpected 206 Partial Content starting at byte {start}"
                ))),
            },
            _ => Ok(0),
        }
    }
}

fn mount_point_specificity(path: &Path) -> usize {
    path.components().count()
}

/// The most specific mount point that `path` sits under.
fn owning_mount<'a>(path: &Path, mounts: impl IntoIterator<Item = &'a Path>) -> Option<&'a Path> {
    let path = plainly_spelled(path.to_path_buf());
    mounts
        .into_iter()
        .filter(|mount| path.starts_with(mount))
        .max_by_key(|mount| mount_point_specificity(mount))
}

/// Validates whether a Content-Length value from HEAD response is reliable.
///
/// Returns false if:
/// - Value is None (server didn't provide it)
/// - Value is suspiciously small (< 10KB, likely redirect HTML)
fn is_content_length_valid(content_length: Option<u64>) -> bool {
    match content_length {
        Some(size) => size >= MIN_VALID_MODEL_SIZE,
        None => false,
    }
}

#[async_trait]
impl DownloadEngine for HttpDownloadEngine {
    async fn download(&self, options: DownloadOptions) -> Result<DownloadResult, DownloadError> {
        let mut resume_from = options.resume_from;

        // Every byte is already on disk: hash it, with no request at all.
        if let (Some(total), Some(offset)) = (options.known_total, resume_from) {
            if total > 0 && offset == total {
                return self
                    .complete_from_local_file(
                        &options.url,
                        &options.destination,
                        total,
                        options.progress_callback.as_ref(),
                    )
                    .await;
            }
            if total > 0 && offset > total {
                warn!(
                    url = %options.url,
                    offset = offset,
                    total = total,
                    "Partial file exceeds expected size; restarting download from byte 0"
                );
                let _ = tokio::fs::remove_file(&options.destination).await;
                resume_from = None;
            }
        }

        let (head_total_bytes, final_url) = self
            .get_file_size(&options.url, options.auth_token.as_deref())
            .await?;
        let expected_total_bytes = options.known_total.or(head_total_bytes);

        if let (Some(total), Some(offset)) = (expected_total_bytes, resume_from) {
            if total > 0 && offset > total {
                warn!(
                    url = %options.url,
                    offset = offset,
                    total = total,
                    "Partial file exceeds remote size; restarting download from byte 0"
                );
                let _ = tokio::fs::remove_file(&options.destination).await;
                resume_from = None;
            }
        }

        if options.auth_token.is_some() && !may_forward_authorization(&options.url, &final_url) {
            warn!(
                source_url = %options.url,
                target_url = %final_url,
                "Refusing to forward download authorization to a redirect target"
            );
        }

        debug!(
            original_url = %options.url,
            final_url = %final_url,
            expected_total_bytes = ?expected_total_bytes,
            "Starting download with expected size and final URL from HEAD request"
        );

        if let Some(total_bytes) = expected_total_bytes {
            let remaining_bytes = total_bytes.saturating_sub(resume_from.unwrap_or(0));
            if remaining_bytes > 0 {
                Self::check_disk_space(&options.destination, remaining_bytes)?;
            }
        }

        self.download_with_retry_from_source(
            &options.url,
            &final_url,
            &options.destination,
            resume_from,
            options.progress_callback,
            options.auth_token.as_deref(),
            expected_total_bytes,
        )
        .await
    }

    async fn get_file_size(
        &self,
        url: &str,
        auth_token: Option<&str>,
    ) -> Result<(Option<u64>, String), DownloadError> {
        debug!(url = %url, "Getting file size via HEAD request");
        self.validate_url(url)?;

        let no_redirect_client = &self.no_redirect_client;

        // Follow redirects manually so Authorization is preserved across trusted
        // HuggingFace host hops (e.g. hf.co -> huggingface.co) even when
        // `x-linked-size` is absent, and stripped on untrusted hosts.
        let mut current_url = url.to_string();
        let mut head_response = None;
        for hop in 0..=MAX_REDIRECTS {
            let mut request = no_redirect_client
                .head(&current_url)
                .timeout(SIZE_PROBE_TIMEOUT);
            if let Some(token) = auth_token.filter(|_| may_forward_authorization(url, &current_url))
            {
                request = request.bearer_auth(token);
            }
            let response = request.send().await.map_err(|e| {
                DownloadError::NetworkError(format!("HEAD request failed: {}", WithCauses(&e)))
            })?;

            if response.status().is_redirection() {
                if let Some(size_header) = response.headers().get("x-linked-size") {
                    if let Ok(size_str) = size_header.to_str() {
                        if let Ok(size) = size_str.parse::<u64>() {
                            let final_url =
                                if let Some(location) = response.headers().get("location") {
                                    let location = location.to_str().map_err(|error| {
                                        DownloadError::InvalidResponse(format!(
                                            "Redirect Location is not valid text: {error}"
                                        ))
                                    })?;
                                    self.resolve_redirect(&current_url, location)?
                                } else {
                                    current_url.clone()
                                };

                            info!(
                                url = %url,
                                final_url = %final_url,
                                file_size = size,
                                "Found file size in HuggingFace redirect header (x-linked-size)"
                            );

                            return Ok((Some(size), final_url));
                        }
                    }
                }

                if let Some(location) = response.headers().get("location") {
                    if hop == MAX_REDIRECTS {
                        return Err(DownloadError::NetworkError(
                            "Too many redirects during HEAD probe".to_string(),
                        ));
                    }
                    let location = location.to_str().map_err(|error| {
                        DownloadError::InvalidResponse(format!(
                            "Redirect Location is not valid text: {error}"
                        ))
                    })?;
                    current_url = self.resolve_redirect(&current_url, location)?;
                    continue;
                }
            }

            head_response = Some(response);
            break;
        }

        let response = head_response.ok_or_else(|| {
            DownloadError::NetworkError("HEAD request exceeded redirect limit".to_string())
        })?;
        let status = response.status();
        let final_url = current_url;

        if !status.is_success() {
            let status_code = status.as_u16();
            let error_message = match status {
                StatusCode::NOT_FOUND => "File not found (404)".to_string(),
                StatusCode::FORBIDDEN => "Access forbidden (403)".to_string(),
                StatusCode::UNAUTHORIZED => "Authentication required (401)".to_string(),
                _ => format!("HTTP error {}", status_code),
            };

            error!(
                url = %url,
                status = status_code,
                "HEAD request failed"
            );

            return Err(DownloadError::HttpError {
                status: status_code,
                message: error_message,
            });
        }

        // Try to get content length from HEAD response
        let content_length = response
            .content_length()
            .or_else(|| {
                // HuggingFace returns file size in x-linked-size header (check this first)
                response
                    .headers()
                    .get("x-linked-size")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
            })
            .or_else(|| {
                // Fallback: parse Content-Length header manually
                response
                    .headers()
                    .get(header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
            });

        if final_url != url {
            info!(
                original_url = %url,
                final_url = %final_url,
                "HEAD request followed redirects"
            );
        }

        debug!(
            url = %url,
            final_url = %final_url,
            status = %status,
            content_length = ?content_length,
            "HEAD request completed"
        );

        if !is_content_length_valid(content_length) {
            if let Some(size) = content_length {
                warn!(
                    url = %final_url,
                    content_length = size,
                    min_valid_size = MIN_VALID_MODEL_SIZE,
                    "HEAD Content-Length is suspiciously small (likely redirect HTML), falling back to GET Range probe"
                );
            } else {
                debug!(
                    url = %final_url,
                    "HEAD request didn't return content length, trying GET with Range: bytes=0-0"
                );
            }

            debug!(url = %final_url, "Sending GET Range probe to determine file size");

            let mut range_url = final_url.clone();
            let mut range_response_opt = None;
            for hop in 0..=MAX_REDIRECTS {
                let mut range_request = no_redirect_client
                    .get(&range_url)
                    .header(header::RANGE, "bytes=0-0")
                    .timeout(SIZE_PROBE_TIMEOUT);
                if let Some(token) =
                    auth_token.filter(|_| may_forward_authorization(url, &range_url))
                {
                    range_request = range_request.bearer_auth(token);
                }
                let range_response = range_request.send().await.map_err(|e| {
                    error!(
                        url = %range_url,
                        error = %WithCauses(&e),
                        "Range GET request failed - connection error or timeout"
                    );
                    DownloadError::NetworkError(format!(
                        "Range GET request failed: {}",
                        WithCauses(&e)
                    ))
                })?;

                if range_response.status().is_redirection() {
                    if let Some(size_header) = range_response.headers().get("x-linked-size") {
                        if let Ok(size_str) = size_header.to_str() {
                            if let Ok(size) = size_str.parse::<u64>() {
                                let resolved = if let Some(location) =
                                    range_response.headers().get("location")
                                {
                                    let location = location.to_str().map_err(|error| {
                                        DownloadError::InvalidResponse(format!(
                                            "Redirect Location is not valid text: {error}"
                                        ))
                                    })?;
                                    self.resolve_redirect(&range_url, location)?
                                } else {
                                    range_url.clone()
                                };
                                return Ok((Some(size), resolved));
                            }
                        }
                    }
                    if let Some(location) = range_response.headers().get("location") {
                        if hop == MAX_REDIRECTS {
                            warn!(url = %final_url, "Range GET exceeded redirect limit");
                            return Ok((None, final_url));
                        }
                        let location = location.to_str().map_err(|error| {
                            DownloadError::InvalidResponse(format!(
                                "Redirect Location is not valid text: {error}"
                            ))
                        })?;
                        range_url = self.resolve_redirect(&range_url, location)?;
                        continue;
                    }
                }

                range_response_opt = Some(range_response);
                break;
            }

            let Some(range_response) = range_response_opt else {
                return Ok((None, final_url));
            };

            let range_status = range_response.status();
            let range_final_url = range_url;

            if !range_status.is_success() && range_status != StatusCode::PARTIAL_CONTENT {
                warn!(
                    url = %final_url,
                    status = %range_status,
                    "Range GET request failed, proceeding without file size"
                );
                return Ok((None, final_url));
            }

            // Try multiple methods to get file size from Range response
            let range_content_length = range_response
                .headers()
                .get("x-linked-size")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .or_else(|| {
                    range_response
                        .headers()
                        .get(header::CONTENT_RANGE)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| {
                            s.split('/')
                                .nth(1)
                                .and_then(|size_str| size_str.parse::<u64>().ok())
                        })
                })
                .or_else(|| {
                    // On 206 Partial Content, Content-Length is the 1-byte slice length
                    // (RFC 9110 §14.4), not the total file size; only fall back on 200 OK.
                    if range_status != StatusCode::OK {
                        return None;
                    }
                    range_response
                        .headers()
                        .get(header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                });

            debug!(
                url = %final_url,
                range_final_url = %range_final_url,
                status = %range_status,
                content_length = ?range_content_length,
                headers = ?range_response.headers(),
                "Range GET request completed"
            );

            Ok((range_content_length, range_final_url))
        } else {
            info!(
                url = %final_url,
                content_length = ?content_length,
                "Using HEAD Content-Length (valid size)"
            );
            Ok((content_length, final_url))
        }
    }

    async fn supports_resume(&self, url: &str) -> Result<bool, DownloadError> {
        debug!(url = %url, "Checking resume support");
        self.validate_url(url)?;

        let response = self.client.head(url).send().await.map_err(|e| {
            DownloadError::NetworkError(format!("HEAD request failed: {}", WithCauses(&e)))
        })?;

        let status = response.status();

        if !status.is_success() {
            let status_code = status.as_u16();
            error!(
                url = %url,
                status = status_code,
                "HEAD request failed while checking resume support"
            );

            return Err(DownloadError::HttpError {
                status: status_code,
                message: format!("HTTP error {}", status_code),
            });
        }

        let supports_resume = response
            .headers()
            .get(header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|v| v == "bytes")
            .unwrap_or(false);

        debug!(url = %url, supports_resume = supports_resume, "Resume support check completed");

        Ok(supports_resume)
    }
}

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used)] // Test/mock code - unwrap() is acceptable for test infrastructure
pub mod mock;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod redirect_security_tests {
    use super::*;

    #[test]
    fn resolve_redirect_location_rejects_http_downgrade_and_private_targets() {
        let origin = "https://huggingface.co/org/model/resolve/main/model.gguf";

        // Valid relative and cross-host HTTPS redirects succeed.
        assert_eq!(
            resolve_redirect_location(origin, "https://cdn-lfs.huggingface.co/blobs/abc")
                .ok()
                .as_deref(),
            Some("https://cdn-lfs.huggingface.co/blobs/abc")
        );

        // HTTPS -> HTTP downgrade must be rejected.
        assert!(matches!(
            resolve_redirect_location(origin, "http://cdn-lfs.huggingface.co/blobs/abc"),
            Err(DownloadError::InvalidUrl(_))
        ));

        // Loopback, private, link-local metadata, and localhost targets must be rejected.
        for blocked in [
            "https://127.0.0.1/secret",
            "https://[::1]/secret",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.1/internal",
            "https://localhost/admin",
            "https://sub.localhost/admin",
        ] {
            assert!(
                matches!(
                    resolve_redirect_location(origin, blocked),
                    Err(DownloadError::InvalidUrl(_))
                ),
                "expected blocked redirect target to fail: {blocked}"
            );
        }
    }

    #[tokio::test]
    async fn supports_resume_rejects_http_and_loopback_urls() {
        let engine = HttpDownloadEngine::new();
        assert!(engine.is_ok());
        let Ok(engine) = engine else {
            return;
        };
        assert!(matches!(
            engine
                .supports_resume("http://127.0.0.1:9/model.gguf")
                .await,
            Err(DownloadError::InvalidUrl(_))
        ));
        assert!(matches!(
            engine
                .supports_resume("https://169.254.169.254/latest/meta-data/")
                .await,
            Err(DownloadError::InvalidUrl(_))
        ));
        assert!(matches!(
            engine
                .get_file_size("http://example.com/model.gguf", None)
                .await,
            Err(DownloadError::InvalidUrl(_))
        ));
        assert!(matches!(
            engine
                .get_file_size("https://127.0.0.1/model.gguf", None)
                .await,
            Err(DownloadError::InvalidUrl(_))
        ));
    }

    #[tokio::test]
    async fn proxy_aware_resolver_blocks_private_resolution_on_direct_connections() {
        use reqwest::dns::Resolve;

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
        use reqwest::dns::Resolve;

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

    #[test]
    fn configured_https_proxy_hosts_respects_precedence_and_disable_flags() {
        use std::collections::HashMap;

        let hosts_for = |pairs: &[(&str, &str)], os: Option<&str>| {
            let map: HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            configured_https_proxy_hosts_from(
                move |k| map.get(k).cloned(),
                || os.map(ToOwned::to_owned),
            )
        };

        // No proxy anywhere -> empty set.
        assert!(hosts_for(&[], None).is_empty());

        // HTTPS_PROXY hostname (with credentials, uppercase, trailing dot) is normalized.
        assert_eq!(
            hosts_for(
                &[("HTTPS_PROXY", "http://user:pass@PROXY.CORP.LOCAL.:8080")],
                None
            ),
            HashSet::from(["proxy.corp.local".to_string()])
        );

        // Bare host:port without scheme works like hyper-util.
        assert_eq!(
            hosts_for(&[("https_proxy", "proxy.internal:3128")], None),
            HashSet::from(["proxy.internal".to_string()])
        );

        // IP-literal HTTPS_PROXY takes precedence over ALL_PROXY and exempts no domain.
        assert!(hosts_for(
            &[
                ("HTTPS_PROXY", "http://10.0.0.1:8080"),
                ("ALL_PROXY", "http://fallback.corp.local:8080"),
            ],
            None
        )
        .is_empty());

        // Falls back to ALL_PROXY when HTTPS_PROXY and OS proxy are absent.
        assert_eq!(
            hosts_for(&[("ALL_PROXY", "socks5://socks.corp.local:1080")], None),
            HashSet::from(["socks.corp.local".to_string()])
        );

        // Uses OS proxy when env HTTPS_PROXY is unset; env HTTPS_PROXY overrides OS proxy.
        assert_eq!(
            hosts_for(&[], Some("os-proxy.corp.local:8080")),
            HashSet::from(["os-proxy.corp.local".to_string()])
        );
        assert_eq!(
            hosts_for(
                &[("HTTPS_PROXY", "http://env-proxy.corp.local:8080")],
                Some("os-proxy.corp.local:8080")
            ),
            HashSet::from(["env-proxy.corp.local".to_string()])
        );

        // LATTICE_DISABLE_SYSTEM_PROXY disables proxy exemptions unless "0" or "false".
        assert!(hosts_for(
            &[
                ("LATTICE_DISABLE_SYSTEM_PROXY", "1"),
                ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
            ],
            Some("os-proxy.corp.local:8080")
        )
        .is_empty());
        assert_eq!(
            hosts_for(
                &[
                    ("LATTICE_DISABLE_SYSTEM_PROXY", "false"),
                    ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
                ],
                None
            ),
            HashSet::from(["proxy.corp.local".to_string()])
        );

        // CGI REQUEST_METHOD guard disables env/system proxies just like hyper-util.
        assert!(hosts_for(
            &[
                ("REQUEST_METHOD", "GET"),
                ("HTTPS_PROXY", "http://proxy.corp.local:8080"),
            ],
            Some("os-proxy.corp.local:8080")
        )
        .is_empty());

        // Unsupported proxy scheme is ignored.
        assert!(hosts_for(&[("HTTPS_PROXY", "ftp://proxy.corp.local:21")], None).is_empty());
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
        let direct_client = reqwest_client_builder()
            .no_proxy()
            .dns_resolver(Arc::new(ProxyAwarePublicResolver::with_allowed_proxy_hosts(
                HashSet::new(),
            )))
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

            let proxy =
                reqwest::Proxy::https(format!("http://{proxy_host}:{proxy_port}")).unwrap();
            let proxied_client = reqwest_client_builder()
                .no_proxy()
                .proxy(proxy)
                .dns_resolver(Arc::new(
                    ProxyAwarePublicResolver::with_allowed_proxy_hosts(allowed_hosts),
                ))
                .build()
                .unwrap();
            let _ = proxied_client
                .head("https://huggingface.co/org/model/resolve/main/model.gguf")
                .send()
                .await;

            let seen = tokio::time::timeout(Duration::from_secs(5), proxy_task)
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
