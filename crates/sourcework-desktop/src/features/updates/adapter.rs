//! Update Checker Adapter Implementation
//!
//! Implements UpdateCheckerPort using Tauri's updater.
//!
//! # Features
//! - Check for application updates
//! - Get current version
//! - Fetch release notes
//! - Provide download URLs
//!
//! # Notes
//! - Uses Tauri's built-in updater when available
//! - Falls back to manual version checking if updater is not configured
//! - Respects update configuration in tauri.conf.json

use async_trait::async_trait;
use semver::Version;
use serde::{Deserialize, Serialize};
use sourcework_core::application::ports::update_checker_port::{UpdateCheckerPort, UpdateInfoData};
use sourcework_core::shared::error::WithCauses;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::http::reqwest_client_builder;
use std::cmp::Ordering;
use tracing::{error, info};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const BUILD_REVISION: &str = env!("SOURCEWORK_BUILD_REVISION");
const GIT_SHA: &str = env!("SOURCEWORK_GIT_SHA");
const BUILD_DATE: &str = env!("SOURCEWORK_BUILD_DATE");
const GITHUB_REPO: &str = "J-Reed700/sourcework";
const GITHUB_API_BASE: &str = "https://api.github.com/repos";

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedReleaseVersion {
    version: Version,
    revision: Option<u64>,
}

impl ParsedReleaseVersion {
    fn is_newer_than(&self, current: &Self) -> bool {
        match self.version.cmp_precedence(&current.version) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => match (current.revision, self.revision) {
                (Some(cur), Some(lat)) => lat > cur,
                // A build without a revision was made from source and may well
                // be newer than any release of the same version.
                (None, _) | (_, None) => false,
            },
        }
    }

    fn display_version(&self) -> String {
        match self.revision {
            Some(rev) => format!("{}-r{rev}", self.version),
            None => self.version.to_string(),
        }
    }
}

/// Parse an application version or release tag (`app/v<M>.<m>.<p>-r<rev>`,
/// `v<M>.<m>.<p>`, `<M>.<m>.<p>-r<rev>`, or plain SemVer).
///
/// Rejects non-app namespaced tags such as `llama/v0.7.0-r3`.
fn parse_release_version(value: &str) -> std::result::Result<ParsedReleaseVersion, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("empty version string".to_string());
    }

    let without_prefix = if trimmed.contains('/') {
        let rest = trimmed
            .strip_prefix("app/v")
            .ok_or_else(|| format!("non-app release tag: {trimmed}"))?;
        if rest.contains('/') {
            return Err(format!(
                "unexpected path separator in release tag: {trimmed}"
            ));
        }
        rest
    } else {
        trimmed.strip_prefix('v').unwrap_or(trimmed)
    };

    let (base, revision) = match without_prefix.rsplit_once("-r") {
        Some((prefix, rev_str))
            if !prefix.contains('+')
                && !rev_str.is_empty()
                && rev_str.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let rev = rev_str
                .parse::<u64>()
                .map_err(|err| format!("invalid release revision '{rev_str}': {err}"))?;
            (prefix, Some(rev))
        }
        _ => (without_prefix, None),
    };

    let version = Version::parse(base).map_err(|err| err.to_string())?;
    Ok(ParsedReleaseVersion { version, revision })
}

fn current_app_version() -> String {
    match BUILD_REVISION.trim().parse::<u64>() {
        Ok(rev) => format!("{APP_VERSION}-r{rev}"),
        Err(_) => APP_VERSION.to_string(),
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    prerelease: bool,
    draft: bool,
}

/// Update checker using GitHub releases API
pub struct UpdateCheckerAdapter {
    api_base: String,
    repo: String,
    current_version: String,
    build_date: Option<String>,
    commit_hash: Option<String>,
    client: std::result::Result<reqwest::Client, String>,
}

impl UpdateCheckerAdapter {
    pub fn new() -> Self {
        Self::with_repo(GITHUB_REPO.to_string())
    }

    pub fn with_repo(repo: String) -> Self {
        Self::build(GITHUB_API_BASE.to_string(), repo, current_app_version())
    }

    #[cfg(test)]
    fn with_api_base(api_base: String, repo: String) -> Self {
        Self::build(api_base, repo, current_app_version())
    }

    #[cfg(test)]
    fn with_api_base_and_version(api_base: String, repo: String, current_version: String) -> Self {
        Self::build(api_base, repo, current_version)
    }

    fn build(api_base: String, repo: String, current_version: String) -> Self {
        let client = reqwest_client_builder()
            .user_agent("Sourcework-Desktop")
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", WithCauses(&e)));
        Self {
            api_base,
            repo,
            current_version,
            build_date: non_empty(BUILD_DATE),
            commit_hash: non_empty(GIT_SHA),
            client,
        }
    }

    /// Fetch latest release from GitHub API
    async fn fetch_latest_release(&self) -> Result<GitHubRelease> {
        let url = format!("{}/{}/releases/latest", self.api_base, self.repo);

        let client = self
            .client
            .as_ref()
            .map_err(|e| AppError::Network(e.clone()))?;

        let response = client.get(&url).send().await.map_err(|e| {
            AppError::Network(format!("Failed to fetch release info: {}", WithCauses(&e)))
        })?;

        if !response.status().is_success() {
            return Err(AppError::Network(format!(
                "GitHub API returned status: {}",
                response.status()
            )));
        }

        let release: GitHubRelease = response.json().await.map_err(|e| {
            AppError::Serialization(format!("Failed to parse release info: {}", WithCauses(&e)))
        })?;

        Ok(release)
    }

    /// Compare version strings according to Semantic Versioning and numeric `-r<rev>` revisions.
    fn is_newer_version(&self, current: &str, latest: &str) -> bool {
        match (
            parse_release_version(current),
            parse_release_version(latest),
        ) {
            (Ok(current), Ok(latest)) => latest.is_newer_than(&current),
            (current_result, latest_result) => {
                tracing::warn!(
                    current,
                    latest,
                    current_error = ?current_result.err(),
                    latest_error = ?latest_result.err(),
                    "Ignoring update comparison with an invalid or non-app release version"
                );
                false
            }
        }
    }
}

impl Default for UpdateCheckerAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl UpdateCheckerPort for UpdateCheckerAdapter {
    async fn check_for_updates(&self) -> Result<UpdateInfoData, AppError> {
        info!(
            "Checking for updates (current version: {})",
            self.current_version
        );

        let release = match self.fetch_latest_release().await {
            Ok(release) => release,
            Err(e) => {
                error!("Failed to check for updates: {}", e);
                return Err(e);
            }
        };

        // Skip drafts and prereleases
        if release.draft || release.prerelease {
            return Ok(UpdateInfoData {
                available: false,
                current_version: self.current_version.clone(),
                latest_version: None,
                download_url: None,
                release_notes: None,
            });
        }

        let parsed_latest = match parse_release_version(&release.tag_name) {
            Ok(parsed) => parsed,
            Err(err) => {
                tracing::warn!(
                    tag = %release.tag_name,
                    error = %err,
                    "Ignoring latest GitHub release with non-app or invalid tag"
                );
                return Ok(UpdateInfoData {
                    available: false,
                    current_version: self.current_version.clone(),
                    latest_version: None,
                    download_url: None,
                    release_notes: None,
                });
            }
        };

        let latest_version = parsed_latest.display_version();
        let available = self.is_newer_version(&self.current_version, &release.tag_name);

        if available {
            info!(
                "Update available: {} -> {}",
                self.current_version, latest_version
            );
        } else {
            info!("Already on latest version");
        }

        let download_url = url::Url::parse(&release.html_url)
            .ok()
            .filter(|parsed| {
                parsed.scheme() == "https"
                    && matches!(parsed.host_str(), Some("github.com" | "www.github.com"))
            })
            .map(|parsed| parsed.to_string());

        Ok(UpdateInfoData {
            available,
            current_version: self.current_version.clone(),
            latest_version: Some(latest_version),
            download_url,
            release_notes: release.body,
        })
    }

    fn get_current_version(&self) -> String {
        self.current_version.clone()
    }

    fn get_build_date(&self) -> Option<String> {
        self.build_date.clone()
    }

    fn get_commit_hash(&self) -> Option<String> {
        self.commit_hash.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn test_get_current_version() {
        let adapter = UpdateCheckerAdapter::new();
        let version = adapter.get_current_version();
        assert!(!version.is_empty());
    }

    #[test]
    fn test_version_comparison() {
        let adapter = UpdateCheckerAdapter::new();

        // Newer versions
        assert!(adapter.is_newer_version("1.0.0", "1.0.1"));
        assert!(adapter.is_newer_version("1.0.0", "1.1.0"));
        assert!(adapter.is_newer_version("1.0.0", "2.0.0"));
        assert!(adapter.is_newer_version("v1.0.0", "v1.0.1"));

        // App release tags with numeric -r<rev> ordering
        assert!(adapter.is_newer_version("app/v1.0.0-r9", "app/v1.0.0-r19"));
        assert!(!adapter.is_newer_version("app/v1.0.0-r19", "app/v1.0.0-r9"));
        assert!(!adapter.is_newer_version("app/v1.0.0-r19", "app/v1.0.0-r19"));
        assert!(adapter.is_newer_version("1.0.0-r9", "app/v1.0.0-r19"));
        assert!(!adapter.is_newer_version("1.0.0-r19", "app/v1.0.0-r19"));
        assert!(adapter.is_newer_version("app/v1.0.0-r19", "app/v1.1.0-r1"));
        assert!(!adapter.is_newer_version("app/v1.1.0-r1", "app/v1.0.0-r99"));
        assert!(!adapter.is_newer_version("1.0.0", "app/v1.0.0-r19"));
        assert!(adapter.is_newer_version("1.0.0", "app/v1.1.0-r1"));
        assert!(!adapter.is_newer_version("1.0.0-r19", "v1.0.0"));

        // Non-app namespaced tags (e.g. llama sidecar releases) are rejected
        assert!(!adapter.is_newer_version("1.0.0", "llama/v0.7.0-r3"));
        assert!(!adapter.is_newer_version("0.1.0", "llama/v0.7.0-r3"));
        assert!(!adapter.is_newer_version("1.0.0", "llama/v2.0.0-r1"));
        assert!(!adapter.is_newer_version("1.0.0", "app/1.1.0-r1"));
        assert!(!adapter.is_newer_version("1.0.0", "app/v1.1.0/extra"));
        assert!(!adapter.is_newer_version("1.0.0", "vv1.1.0"));

        // Same version
        assert!(!adapter.is_newer_version("1.0.0", "1.0.0"));
        assert!(!adapter.is_newer_version("v1.0.0", "v1.0.0"));
        assert!(!adapter.is_newer_version("1.0.0", "1.0.0+build.2"));
        assert!(!adapter.is_newer_version("1.0.0", "1.0.0+build-r2"));

        // Older versions
        assert!(!adapter.is_newer_version("1.0.1", "1.0.0"));
        assert!(!adapter.is_newer_version("1.1.0", "1.0.9"));
        assert!(!adapter.is_newer_version("2.0.0", "1.9.9"));

        // Pre-release identifiers participate in precedence (not confused with -r<rev>).
        assert!(adapter.is_newer_version("1.0.0-beta.1", "1.0.0"));
        assert!(!adapter.is_newer_version("1.0.0", "1.0.0-beta.1"));
        assert!(adapter.is_newer_version("1.0.0-rc.1", "1.0.0"));
        assert!(!adapter.is_newer_version("1.0.0", "1.0.0-rc.1"));

        // Partial, overflowed, or malformed versions are not silently reinterpreted.
        assert!(!adapter.is_newer_version("1.0", "1.0.0"));
        assert!(!adapter.is_newer_version("not-a-version", "2.0.0"));
        assert!(!adapter.is_newer_version("1.0.0", "app/v1.0.0-r99999999999999999999999"));
    }

    #[tokio::test]
    async fn test_check_updates_parses_app_release_tags_and_rejects_sidecar_tags() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/J-Reed700/sourcework/releases/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "tag_name": "app/v1.0.0-r19",
                "html_url": "https://github.com/J-Reed700/sourcework/releases/tag/app/v1.0.0-r19",
                "body": "Release notes",
                "prerelease": false,
                "draft": false
            })))
            .mount(&server)
            .await;

        let older = UpdateCheckerAdapter::with_api_base_and_version(
            server.uri(),
            "J-Reed700/sourcework".to_string(),
            "1.0.0-r9".to_string(),
        );
        let update = older.check_for_updates().await;
        assert!(update.is_ok());
        if let Ok(info) = update {
            assert!(info.available);
            assert_eq!(info.latest_version.as_deref(), Some("1.0.0-r19"));
            assert_eq!(
                info.download_url.as_deref(),
                Some("https://github.com/J-Reed700/sourcework/releases/tag/app/v1.0.0-r19")
            );
        }

        let current = UpdateCheckerAdapter::with_api_base_and_version(
            server.uri(),
            "J-Reed700/sourcework".to_string(),
            "1.0.0-r19".to_string(),
        );
        let same = current.check_for_updates().await;
        assert!(same.is_ok());
        if let Ok(info) = same {
            assert!(!info.available);
            assert_eq!(info.latest_version.as_deref(), Some("1.0.0-r19"));
        }

        let sidecar_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/J-Reed700/sourcework/releases/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "tag_name": "llama/v2.0.0-r1",
                "html_url": "https://github.com/J-Reed700/sourcework/releases/tag/llama/v2.0.0-r1",
                "body": "Sidecar only",
                "prerelease": false,
                "draft": false
            })))
            .mount(&sidecar_server)
            .await;

        let adapter = UpdateCheckerAdapter::with_api_base_and_version(
            sidecar_server.uri(),
            "J-Reed700/sourcework".to_string(),
            "1.0.0-r19".to_string(),
        );
        let sidecar = adapter.check_for_updates().await;
        assert!(sidecar.is_ok());
        if let Ok(info) = sidecar {
            assert!(!info.available);
            assert!(info.latest_version.is_none());
            assert!(info.download_url.is_none());
        }
    }

    #[tokio::test]
    async fn test_check_updates_propagates_network_or_not_found_error() {
        let adapter = UpdateCheckerAdapter::with_api_base(
            "http://127.0.0.1:9".to_string(),
            "nonexistent/repo".to_string(),
        );
        let result = adapter.check_for_updates().await;
        assert!(result.is_err(), "failed release lookup must return Err");
        if let Err(err) = result {
            assert!(
                matches!(err, AppError::Network(_)),
                "unexpected error: {err}"
            );
        }
    }

    #[test]
    fn test_custom_repo() {
        let adapter = UpdateCheckerAdapter::with_repo("custom/repo".to_string());
        assert_eq!(adapter.repo, "custom/repo");
    }
}
