//! Preparing a file for import: validation, extraction, chunking and embedding, before any transaction.

use std::path::{Path, PathBuf};

use tracing::instrument;

use crate::dto::IndexFileRequestDto;
use crate::mapper::IndexingMapper;
use crate::metadata_extraction::MetadataExtractor;
use sourcework_core::application::factories::FileMetadataFactory;
use sourcework_core::application::ports::ImportedBlob;
use sourcework_core::domain::entities::Document;
use sourcework_core::domain::value_objects::{Checksum, FileMetadata};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::{materialize_cas_alias, sibling_cas_path};
use sourcework_core::shared::memory_admission::{check_indexing_admission, MemoryOperation};
use sourcework_core::shared::types::ValidatedFilePath;
use sourcework_store::document;

use super::{
    remove_unused_alias, Destination, Embedding, EmbeddingWithVector, IndexFileUseCase,
    PrepareForIndexingOutcome, PreparedDocument,
};

/// The document an imported file becomes.
enum Becomes {
    New,
    /// The one that has this content already, indexed again.
    Same(Document),
    /// The one that has the file's earlier content, brought up to date.
    Newer(Document),
}

impl IndexFileUseCase {
    /// Prepare a file for its destination (extraction + embeddings) WITHOUT
    /// opening a transaction. Returns the aggregate and embeddings ready to be
    /// saved.
    ///
    /// For the library, only library documents (`owner_conversation_id IS NULL`)
    /// count as duplicates, so a private chat attachment can never shadow an
    /// import. For a conversation, library documents count first (preserving
    /// already-filed rows) and then chat attachments, so re-attaching a file to
    /// another chat reuses the attachment row under the caller's ownership
    /// transfer rule.
    #[instrument(skip(self, request), fields(file_path = %request.path))]
    pub async fn prepare(
        &self,
        request: IndexFileRequestDto,
        destination: Destination<'_>,
    ) -> Result<PrepareForIndexingOutcome> {
        let earlier = match destination {
            Destination::NewVersionOf(id) => {
                let found = self.document_repo.find_by_id(id).await?;
                Some(found.ok_or_else(|| AppError::NotFound(format!("Document not found: {id}")))?)
            }
            Destination::Library | Destination::Conversation(_) => None,
        };
        let source_path = ValidatedFilePath::new(PathBuf::from(&request.path))?;
        self.validate_supported_file(source_path.as_path())?;
        let content_hash = self
            .file_storage
            .compute_hash(source_path.as_path())
            .await?;
        let content_checksum = Checksum::new(content_hash.clone())?;

        let requested_context: Option<
            sourcework_core::domain::value_objects::source_context::SourceContext,
        > = request
            .metadata
            .as_ref()
            .and_then(|m| m.get("source_context"))
            .map(|s| serde_json::from_str(s))
            .transpose()?;
        if let Some(context) = &requested_context {
            context.group.validate()?;
        }
        // Whether this import leaves the document that has the content as it is.
        // An edited file never changes a document it did not become. Any other
        // import indexes one without passages, which is still waiting for that,
        // or could not be indexed before.
        let is_settled = |existing: &Document| {
            earlier.is_some()
                || (!existing.chunks().is_empty()
                    && requested_context
                        .as_ref()
                        .is_none_or(|context| Some(context) == existing.source_context()))
        };
        let mut existing = self
            .find_existing_for_import(&content_checksum, destination)
            .await?;
        if let Some(existing) = &existing {
            if is_settled(existing) {
                // The previous attempt may have committed SQLite and then failed
                // while publishing to runtime search. Finish that step on retry.
                self.publish_stored_document(existing.id().as_str()).await?;
                return Ok(PrepareForIndexingOutcome::Duplicate {
                    document_id: existing.id().to_string(),
                });
            }
        }

        let source_metadata = self.file_storage.metadata(source_path.as_path()).await?;
        check_indexing_admission(
            source_path.as_path(),
            source_metadata.size,
            self.memory_probe.available_memory_bytes(),
        )
        .into_result(
            MemoryOperation::Index,
            source_path.as_path(),
            source_metadata.size,
        )?;

        let already_in_library = self.content_storage.exists_by_hash(&content_hash).await?;
        // Before the copy: a blob this import writes is never on disk without
        // the record that lets a later start collect it. A copy that fails
        // keeps the record for that reason.
        let mut import_intent = if already_in_library {
            None
        } else {
            self.begin_import(&content_hash).await?
        };
        let ImportedBlob {
            path: library_path,
            hash: library_hash,
            lease,
            created,
        } = self
            .content_storage
            .import_file(source_path.as_path())
            .await?;
        if created && (import_intent.is_none() || library_hash != content_hash) {
            if library_hash != content_hash {
                self.end_import(import_intent.take()).await;
            }
            // The blob went between the check and the copy, or the file changed
            // before the copy, so record the hash actually written.
            import_intent = match self.begin_import(&library_hash).await {
                Ok(intent) => intent,
                Err(error) => {
                    tracing::warn!(%error, hash = %library_hash, "Could not record a blob this import wrote");
                    None
                }
            };
        } else if !created {
            // Another import put the content there first: not this one's.
            self.end_import(import_intent.take()).await;
        }
        let imported_new = created;

        // The file can change between `compute_hash` and the copy. Re-check
        // duplicate ownership against the hash actually copied so an edit that
        // mutated mid-copy never duplicates another document (including one
        // outside CAS or at a sibling alias) or re-indexes its own bytes.
        if library_hash != content_hash {
            let post_copy = async {
                let library_checksum = Checksum::new(library_hash.clone())?;
                self.find_existing_for_import(&library_checksum, destination)
                    .await
            }
            .await;
            let found = match post_copy {
                Ok(found) => found,
                Err(error) => {
                    drop(lease);
                    if imported_new {
                        self.release_failed_import(&library_hash, import_intent)
                            .await;
                    }
                    return Err(error);
                }
            };
            if let Some(found) = &found {
                if is_settled(found) {
                    drop(lease);
                    if imported_new {
                        self.release_failed_import(&library_hash, import_intent)
                            .await;
                    }
                    self.publish_stored_document(found.id().as_str()).await?;
                    return Ok(PrepareForIndexingOutcome::Duplicate {
                        document_id: found.id().to_string(),
                    });
                }
            }
            existing = found;
        }

        // If a file for the Library lands on a deterministic CAS path already occupied
        // by a private chat attachment (`owner_conversation_id IS NOT NULL`),
        // materialize a hardlinked/copied sibling inside `{library_root}/{hash}/`
        // so the Library row commits with `owner_conversation_id = NULL` without
        // colliding with or mutating the private attachment.
        let (effective_library_path, created_alias) = match destination {
            Destination::Library | Destination::NewVersionOf(_) => {
                self.maybe_alias_around_chat_attachment(source_path.as_path(), &library_path)
                    .await?
            }
            Destination::Conversation(_) => (library_path, None),
        };
        let becomes = match (existing, earlier) {
            (Some(existing), _) => Becomes::Same(existing),
            (None, Some(earlier)) => Becomes::Newer(earlier),
            (None, None) => Becomes::New,
        };

        // Everything from here on can fail. When it does and this import is
        // what put the blob on disk, the blob has to go back: nothing will
        // ever reference it.
        let prepared = self
            .build_prepared_document(
                source_path.as_path(),
                effective_library_path.as_path(),
                &library_hash,
                request.chunking_strategy,
                becomes,
                requested_context,
            )
            .await;

        let (document, embeddings) = match prepared {
            Ok(parts) => parts,
            Err(error) => {
                remove_unused_alias(created_alias).await;
                // Release the lease first, or the collector would refuse its
                // own caller's blob as still being imported.
                drop(lease);
                if imported_new {
                    self.release_failed_import(&library_hash, import_intent)
                        .await;
                }
                return Err(error);
            }
        };

        // A document that was already indexed keeps the path it has.
        let created_alias = match created_alias {
            Some(alias) if document.file_path().file_name() != alias.file_name() => {
                remove_unused_alias(Some(alias)).await;
                None
            }
            alias => alias,
        };

        Ok(PrepareForIndexingOutcome::Prepared(Box::new(
            PreparedDocument {
                library_path: document.file_path().display().to_string(),
                document,
                embeddings,
                imported_new,
                import_intent,
                created_alias,
                lease,
            },
        )))
    }

    async fn find_existing_for_import(
        &self,
        checksum: &Checksum,
        destination: Destination<'_>,
    ) -> Result<Option<Document>> {
        if let Some(library_doc) = self.document_repo.find_by_checksum(checksum).await? {
            return Ok(Some(library_doc));
        }
        if !matches!(destination, Destination::Conversation(_)) {
            return Ok(None);
        }
        let mut read = self.database.begin_read().await?;
        let found =
            document::ops::find_any_aggregate_by_checksum_tx(&mut read, checksum.as_str()).await?;
        read.commit().await?;
        Ok(found)
    }

    async fn maybe_alias_around_chat_attachment(
        &self,
        source_path: &Path,
        library_path: &Path,
    ) -> Result<(PathBuf, Option<PathBuf>)> {
        let Some(path_str) = library_path.to_str() else {
            return Ok((library_path.to_path_buf(), None));
        };
        let mut read = self.database.begin_read().await?;
        let owned_by_chat =
            document::ops::is_path_owned_by_conversation(&mut read, path_str).await?;
        read.commit().await?;
        if !owned_by_chat {
            return Ok((library_path.to_path_buf(), None));
        }

        let display_name = source_path
            .file_name()
            .and_then(|name| name.to_str())
            .or_else(|| library_path.file_name().and_then(|name| name.to_str()))
            .unwrap_or("blob");
        let discriminator = format!("lib-{}", uuid::Uuid::new_v4());
        let alias_path = sibling_cas_path(library_path, &discriminator, display_name);
        let created = materialize_cas_alias(library_path, &alias_path).await?;
        Ok((alias_path.clone(), created.then_some(alias_path)))
    }

    /// Extract, chunk, annotate and embed the blob that was just imported.
    ///
    /// Split out from `prepare` so the import's blob lease has a
    /// single, obvious failure boundary: everything in here runs after the
    /// copy, and anything it returns as an error means nothing will ever
    /// reference that blob.
    #[allow(clippy::too_many_arguments)]
    async fn build_prepared_document(
        &self,
        source_path: &Path,
        library_path: &Path,
        library_hash: &str,
        chunking_strategy: crate::dto::ChunkingStrategyDto,
        becomes: Becomes,
        requested_context: Option<
            sourcework_core::domain::value_objects::source_context::SourceContext,
        >,
    ) -> Result<(Document, Vec<EmbeddingWithVector>)> {
        // Heavy work (extraction + chunking + metadata + embeddings) - NO TRANSACTION
        let copy = library_path.to_path_buf();
        let original = source_path.to_path_buf();
        let (raw_metadata, modified_at) = tokio::task::spawn_blocking(move || {
            let metadata = FileMetadataFactory::from_path(&copy)?;
            // The date is the original's. The copy can have another: Linux
            // dates a copy when it is made, and one that was already there came
            // from another file with the same content. It is the only date left
            // when the original has gone since it was copied.
            let modified_at = FileMetadataFactory::from_path(&original)
                .map_or(metadata.modified_at(), |file| file.modified_at());
            Ok::<_, AppError>((metadata, modified_at))
        })
        .await
        .map_err(|e| AppError::InternalError(format!("File metadata task failed: {e}")))??;
        // The library copy's name may be a sibling alias or rewritten to be
        // portable; the document keeps the name of the file being imported.
        let display_name = source_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| raw_metadata.file_name())
            .to_owned();
        let metadata = FileMetadata::new(
            display_name,
            raw_metadata.mime_type().to_owned(),
            raw_metadata.size_bytes(),
            modified_at,
        )?;
        let checksum = Checksum::new(library_hash.to_owned())?;
        let extracted = self.content_extractor.extract_content(library_path).await?;
        let page_ranges = extracted.page_ranges;
        let ocr_pages = extracted.ocr_pages;
        let content = extracted.text;
        self.validate_text_content(source_path, &content)?;

        let library_path_owned = library_path.to_path_buf();
        let document = tokio::task::spawn_blocking(move || -> Result<Document> {
            let chunking_strategy = IndexingMapper::chunking_strategy_to_domain(chunking_strategy)
                .adapt_for_content(&content);
            let metadata_extractor = MetadataExtractor::new();
            let file_ext = match &becomes {
                Becomes::Same(saved) => saved.file_path(),
                Becomes::New | Becomes::Newer(_) => library_path_owned.as_path(),
            }
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
            let language = metadata_extractor.detect_language(&content, file_ext);
            let category =
                metadata_extractor.categorize(&content, metadata.file_name(), metadata.mime_type());
            let quality_score = metadata_extractor.calculate_quality_score(
                &content,
                metadata.size_bytes(),
                metadata.modified_at(),
            );
            let word_count = metadata_extractor.count_words(&content);

            let mut document = match becomes {
                Becomes::New => Document::from_file(
                    ValidatedFilePath::new(library_path_owned)?,
                    metadata,
                    checksum,
                    content,
                    chunking_strategy,
                )?,
                Becomes::Same(mut saved) => {
                    saved.set_mime_type(metadata.mime_type().to_string());
                    saved.reindex(content, chunking_strategy)?;
                    saved
                }
                Becomes::Newer(mut earlier) => {
                    earlier.take_new_version(
                        ValidatedFilePath::new(library_path_owned)?,
                        &metadata,
                        checksum,
                        content,
                        chunking_strategy,
                    )?;
                    earlier
                }
            };
            if let Some(context) = requested_context {
                document.set_source_context(Some(context));
            }
            document.set_language(language);
            document.set_category(category);
            document.set_quality_score(quality_score);
            document.set_word_count(word_count);
            Ok(document)
        })
        .await
        .map_err(|e| AppError::InternalError(format!("Document chunking task failed: {e}")))??;

        let mut document = super::super::embedding_input::prepare_structured(
            document,
            self.embedding_service.as_ref(),
            &page_ranges,
        )
        .await?;
        document.mark_ocr_pages(&ocr_pages);
        let model_identity = self.embedding_service.model_identity();
        let embeddings = super::super::embedding_input::embed_prepared_chunks(
            &document,
            self.embedding_service.as_ref(),
        )
        .await?;
        if self.embedding_service.model_identity() != model_identity
            || embeddings.len() != document.chunks().len()
        {
            return Err(AppError::InvalidState(
                "Embedding model changed or returned an incomplete batch; retry indexing".into(),
            ));
        }
        // Prepare embedding entries without cloning vectors
        let embedding_entries: Vec<(Embedding, Vec<f32>)> = document
            .chunks()
            .iter()
            .zip(embeddings)
            .map(|(chunk, vec)| {
                let embedding =
                    Embedding::new(chunk.id().clone(), model_identity.clone(), vec.len());
                (embedding, vec)
            })
            .collect();

        Ok((document, embedding_entries))
    }

    fn validate_supported_file(&self, path: &Path) -> Result<()> {
        if self.content_extractor.is_supported(path) {
            return Ok(());
        }

        let detected_type = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("unknown")
            .to_string();

        Err(AppError::UnsupportedFileType {
            path: path.display().to_string(),
            detected_type,
        })
    }

    fn validate_text_content(&self, path: &Path, content: &str) -> Result<()> {
        if !content.trim().is_empty() {
            return Ok(());
        }

        Err(AppError::InvalidInput(format!(
            "File contains no extractable text: {}",
            path.display()
        )))
    }
}
