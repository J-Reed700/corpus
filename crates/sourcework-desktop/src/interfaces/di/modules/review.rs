//! Review's adapters: the one place that builds the implementations of the git,
//! forge, and document ports and hands them to the feature as ports.

use crate::features::git_review::di::build;
use crate::features::git_review::service::GitReviewService;
use crate::features::indexing::content_extraction_adapter::ContentExtractionAdapter;
use crate::features::indexing::engine::extraction::{ContentExtractor, ExtractionWorkers};
use crate::infrastructure::persistence::repositories::DocumentRepositoryImpl;
use async_trait::async_trait;
use sourcework_core::application::ports::content_extraction_port::ContentExtractionPort;
use sourcework_core::application::ports::credentials_port::CredentialsPort;
use sourcework_core::application::ports::document_repository_port::DocumentRepositoryPort;
use sourcework_core::application::ports::forge::{
    token_service, ForgeHostSettings, ForgeRegistryFactory, ForgeRegistryPort,
};
use sourcework_core::application::ports::git_repository::GitOpenerPort;
use sourcework_core::application::ports::review_document::{
    ReviewDocumentContent, ReviewDocumentPort,
};
use sourcework_core::application::ports::text_diff::TextDiffPort;
use sourcework_core::domain::git_review::{DocumentSource, ForgeHost};
use sourcework_core::domain::value_objects::FileFormat;
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::{AppError, Result};
use std::path::Path;
use std::sync::Arc;

/// Physical memory guard for loading a single document into an in-memory review
/// string (16 MiB).
///
/// Matches the editor/extraction physical OOM protection ceiling so opening a
/// multi-gigabyte file cannot exhaust desktop RAM during extraction, diffing,
/// or kept-blob storage.
pub const MAX_REVIEW_DOCUMENT_BYTES: u64 = 16 * 1024 * 1024;

/// Review's service, reading repositories with gix and diffing with
/// imara-diff (`sourcework-git`), talking to code hosts through `sourcework-forge`
/// with the tokens in the keychain, and reading disk/Library documents through
/// [`SourceworkReviewDocumentAdapter`]. Files read through a host's API are cached
/// in `<data_dir>/git-review/forge-cache/`, outside `sourcework.db` (design §11.4).
pub(crate) fn git_review_service(
    database: Database,
    credentials: Arc<dyn CredentialsPort>,
    data_dir: &Path,
    extraction_workers: ExtractionWorkers,
) -> Arc<GitReviewService> {
    let opener: Arc<dyn GitOpenerPort> = Arc::new(sourcework_git::GixOpener::new());
    let diff: Arc<dyn TextDiffPort> = Arc::new(sourcework_git::ImaraDiff::new());
    let service = build(database.clone(), opener, diff);
    service.set_data_dir(data_dir.to_path_buf());
    let factory = ForgeFactory {
        builder: sourcework_forge::ForgeRegistryBuilder::new(
            Arc::new(KeychainTokens {
                credentials: Arc::clone(&credentials),
            }),
            data_dir.join("git-review").join("forge-cache"),
        ),
    };
    service.set_forge(Arc::new(factory), credentials);

    let content_extractor: Arc<dyn ContentExtractionPort> = Arc::new(
        ContentExtractionAdapter::new()
            .with_extractor(ContentExtractor::new().with_workers(extraction_workers)),
    );
    let document_repo: Arc<dyn DocumentRepositoryPort> =
        Arc::new(DocumentRepositoryImpl::new(database));
    let documents: Arc<dyn ReviewDocumentPort> = Arc::new(
        SourceworkReviewDocumentAdapter::new(content_extractor, document_repo)
            .with_data_dir(data_dir.to_path_buf()),
    );
    service.set_documents(documents);

    service
}

/// Composition-root adapter combining [`ContentExtractionPort`] and
/// [`DocumentRepositoryPort`] so Review can inspect disk files (plain text,
/// Markdown, PDF, DOCX, ODT, RTF, HTML, etc.) and indexed Library documents
/// without naming `indexing` or `files`.
pub struct SourceworkReviewDocumentAdapter {
    content_extractor: Arc<dyn ContentExtractionPort>,
    document_repo: Arc<dyn DocumentRepositoryPort>,
    data_dir: Option<std::path::PathBuf>,
}

impl SourceworkReviewDocumentAdapter {
    pub fn new(
        content_extractor: Arc<dyn ContentExtractionPort>,
        document_repo: Arc<dyn DocumentRepositoryPort>,
    ) -> Self {
        Self {
            content_extractor,
            document_repo,
            data_dir: None,
        }
    }

    pub fn with_data_dir(mut self, data_dir: std::path::PathBuf) -> Self {
        self.data_dir = Some(data_dir);
        self
    }
}

#[async_trait]
impl ReviewDocumentPort for SourceworkReviewDocumentAdapter {
    async fn read_source(&self, source: &DocumentSource) -> Result<ReviewDocumentContent> {
        match source {
            DocumentSource::File { path } => self.read_disk_file(Path::new(path)).await,
            DocumentSource::Library { document_id, title } => {
                let doc = match self.document_repo.find_by_id(document_id).await {
                    Ok(found) => found,
                    Err(error) => {
                        tracing::debug!(
                            document_id,
                            %error,
                            "Falling back to file-path lookup for Library review document"
                        );
                        None
                    }
                };
                if let Some(doc) = doc {
                    let resolved_title = preferred_title(title, doc.file_name(), document_id);
                    let display_path = if doc.file_name().trim().is_empty() {
                        resolved_title.clone()
                    } else {
                        doc.file_name().to_owned()
                    };
                    let text = doc.reading_text();
                    if !text.is_empty() {
                        let size = u64::try_from(text.len()).unwrap_or(u64::MAX);
                        if size > MAX_REVIEW_DOCUMENT_BYTES {
                            return Err(AppError::InvalidInput(format!(
                                "Document \"{resolved_title}\" exceeds the {} MiB review size limit.",
                                MAX_REVIEW_DOCUMENT_BYTES / (1024 * 1024)
                            )));
                        }
                        return Ok(ReviewDocumentContent {
                            title: resolved_title,
                            display_path,
                            text,
                            mime_type: Some(doc.mime_type().to_owned()),
                            binary: false,
                            size,
                        });
                    }
                    if doc.file_path().exists() {
                        let mut loaded = self.read_disk_file(doc.file_path()).await?;
                        loaded.title = resolved_title;
                        loaded.display_path = display_path;
                        return Ok(loaded);
                    }
                    return Ok(ReviewDocumentContent {
                        title: resolved_title,
                        display_path,
                        text: String::new(),
                        mime_type: Some(doc.mime_type().to_owned()),
                        binary: false,
                        size: 0,
                    });
                }

                let file_path = self.document_repo.find_file_path_by_id(document_id).await?;
                let mut loaded = self.read_disk_file(Path::new(&file_path)).await?;
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    loaded.title = trimmed.to_owned();
                }
                Ok(loaded)
            }
        }
    }

    async fn read_disk_file(&self, path: &Path) -> Result<ReviewDocumentContent> {
        let path_owned = path.to_path_buf();
        let data_dir = self.data_dir.clone();
        // Reject parent traversals, dangling symlinks, and sensitive paths before
        // canonicalizing, then verify regular-file status via `O_NOFOLLOW | O_NONBLOCK`.
        let (canonical, size) =
            tokio::task::spawn_blocking(move || -> Result<(std::path::PathBuf, u64)> {
                sourcework_core::shared::fs::confinement::reject_sensitive_path(
                    &path_owned,
                    data_dir.as_deref(),
                )?;
                let canonical = std::fs::canonicalize(&path_owned).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        AppError::NotFound(format!("File not found: {}", path_owned.display()))
                    } else {
                        AppError::InvalidInput(format!(
                            "Could not open {}: {error}",
                            path_owned.display()
                        ))
                    }
                })?;
                sourcework_core::shared::fs::confinement::reject_sensitive_path(
                    &canonical,
                    data_dir.as_deref(),
                )?;
                let file = sourcework_core::shared::fs::confinement::open_regular_file_nofollow(
                    &canonical,
                )
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::InvalidInput {
                        AppError::InvalidInput(format!(
                            "{} is not a regular file.",
                            canonical.display()
                        ))
                    } else {
                        AppError::InvalidInput(format!(
                            "Could not open {}: {error}",
                            canonical.display()
                        ))
                    }
                })?;
                let metadata = file.metadata().map_err(|error| {
                    AppError::InvalidInput(format!(
                        "Could not read metadata for {}: {error}",
                        canonical.display()
                    ))
                })?;
                let size = metadata.len();
                if size > MAX_REVIEW_DOCUMENT_BYTES {
                    return Err(AppError::InvalidInput(format!(
                        "{} is too large to load into a review ({} MiB limit).",
                        canonical.display(),
                        MAX_REVIEW_DOCUMENT_BYTES / (1024 * 1024)
                    )));
                }
                Ok((canonical, size))
            })
            .await
            .map_err(|error| {
                AppError::InternalError(format!("Review file inspection task failed: {error}"))
            })??;

        let name = canonical
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| canonical.to_string_lossy().into_owned());

        // Audio files report `is_supported == true` for batch-import routing,
        // but require an active Whisper model to transcribe; treat them as
        // binary here rather than failing document/folder reviews.
        if !FileFormat::is_audio_path(&canonical) && self.content_extractor.is_supported(&canonical)
        {
            let extracted = self.content_extractor.extract_content(&canonical).await?;
            return Ok(ReviewDocumentContent {
                title: name.clone(),
                display_path: name,
                text: extracted.text,
                mime_type: Some(extracted.mime_type),
                binary: false,
                size,
            });
        }

        let canonical_read = canonical.clone();
        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            use std::io::Read;
            let file = sourcework_core::shared::fs::confinement::open_regular_file_nofollow(
                &canonical_read,
            )
            .map_err(|error| {
                AppError::InvalidInput(format!(
                    "Could not read {}: {error}",
                    canonical_read.display()
                ))
            })?;
            let mut bytes = Vec::new();
            file.take(MAX_REVIEW_DOCUMENT_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    AppError::InvalidInput(format!(
                        "Could not read {}: {error}",
                        canonical_read.display()
                    ))
                })?;
            if bytes.len() as u64 > MAX_REVIEW_DOCUMENT_BYTES {
                return Err(AppError::InvalidInput(format!(
                    "{} is too large to load into a review ({} MiB limit).",
                    canonical_read.display(),
                    MAX_REVIEW_DOCUMENT_BYTES / (1024 * 1024)
                )));
            }
            Ok(bytes)
        })
        .await
        .map_err(|error| {
            AppError::InternalError(format!("Review file read task failed: {error}"))
        })??;
        if bytes.contains(&0) {
            return Ok(ReviewDocumentContent {
                title: name.clone(),
                display_path: name,
                text: String::new(),
                mime_type: None,
                binary: true,
                size,
            });
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(ReviewDocumentContent {
                title: name.clone(),
                display_path: name,
                text,
                mime_type: None,
                binary: false,
                size,
            }),
            Err(_) => Ok(ReviewDocumentContent {
                title: name.clone(),
                display_path: name,
                text: String::new(),
                mime_type: None,
                binary: true,
                size,
            }),
        }
    }
}

fn preferred_title(requested: &str, file_name: &str, fallback_id: &str) -> String {
    let requested = requested.trim();
    if !requested.is_empty() {
        return requested.to_owned();
    }
    let file_name = file_name.trim();
    if !file_name.is_empty() {
        return file_name.to_owned();
    }
    fallback_id.trim().to_owned()
}

/// Builds `sourcework-forge`'s registry from the hosts the person added. It is
/// built again whenever one is saved or removed, so the builder is kept: the
/// content cache and the rate-limit state of the hosts that did not change
/// carry over from one registry to the next.
struct ForgeFactory {
    builder: sourcework_forge::ForgeRegistryBuilder,
}

impl ForgeRegistryFactory for ForgeFactory {
    fn validate(&self, host: &ForgeHostSettings) -> Result<()> {
        config_of(host).validate()
    }

    fn build(&self, hosts: Vec<ForgeHostSettings>) -> Arc<dyn ForgeRegistryPort> {
        Arc::new(self.builder.build(hosts.iter().map(config_of).collect()))
    }
}

fn config_of(settings: &ForgeHostSettings) -> sourcework_forge::ForgeHostConfig {
    sourcework_forge::ForgeHostConfig {
        host: settings.host.clone(),
        kind: settings.kind,
        api_base: settings.api_base.clone(),
        web_base: settings.web_base.clone(),
        aliases: settings.aliases.clone(),
        read_only: settings.read_only,
    }
}

/// A host's token, read from the keychain on every request, so one saved or
/// removed in Settings takes effect at once and none is held in memory.
struct KeychainTokens {
    credentials: Arc<dyn CredentialsPort>,
}

#[async_trait]
impl sourcework_forge::TokenSource for KeychainTokens {
    async fn token(&self, host: &ForgeHost) -> Result<Option<String>> {
        self.credentials.get_api_key(&token_service(host)).await
    }
}
