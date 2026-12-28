//! Indexing an edited file as the new version of its document, over the real
//! library and database.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use futures::future::BoxFuture;
use futures::FutureExt;
use parking_lot::Mutex;
use sqlx::SqlitePool;
use tempfile::TempDir;

use super::index_file_tests::{
    count, test_pool, MockContentExtractor, MockEmbedder, MockEmbeddingRepo,
};
use crate::features::indexing::dto::{ChunkingStrategyDto, IndexFileRequestDto};
use crate::features::indexing::use_cases::index_file::{
    Destination, ImportOutcome, IndexFileUseCase,
};
use crate::features::indexing::LibraryGc;
use crate::infrastructure::file_system::SecureFileStorage;
use crate::infrastructure::persistence::repositories::DocumentRepositoryImpl;
use crate::infrastructure::storage::{ContentAddressedStorage, FileIntents, FileStore};
use lattice_core::application::ports::{
    ContentAddressedStoragePort, ContentExtractionPort, DocumentRepositoryPort,
    ExtractedContentData, RepositoryPort,
};
use lattice_core::domain::entities::Document;
use lattice_core::shared::error::Result;
use lattice_core::shared::fs::SweepGate;
use lattice_core::shared::persistence::Database;

/// Reads a file's text, once something else has happened if a test asked for
/// that.
#[derive(Default)]
struct Extractor {
    meanwhile: Mutex<Option<BoxFuture<'static, ()>>>,
}

#[async_trait]
impl ContentExtractionPort for Extractor {
    async fn extract_content(&self, path: &Path) -> Result<ExtractedContentData> {
        let meanwhile = self.meanwhile.lock().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile.await;
        }
        MockContentExtractor.extract_content(path).await
    }

    fn is_supported(&self, _path: &Path) -> bool {
        true
    }
}

struct Library {
    dir: TempDir,
    pool: SqlitePool,
    documents: Arc<DocumentRepositoryImpl>,
    storage: Arc<ContentAddressedStorage>,
    intents: FileIntents,
    extractor: Arc<Extractor>,
    index_file: Arc<IndexFileUseCase>,
}

impl Library {
    async fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let pool = test_pool().await;
        let database = Database::new(pool.clone());
        let documents = Arc::new(DocumentRepositoryImpl::new(database.clone()));
        let storage = Arc::new(ContentAddressedStorage::with_root(dir.path().join("lib")));
        let intents = FileIntents::new(database.clone());
        let gate = Arc::new(SweepGate::default());
        gate.open();
        let gc =
            LibraryGc::new(storage.clone(), documents.clone(), gate).with_intents(intents.clone());
        let extractor = Arc::new(Extractor::default());
        let index_file = IndexFileUseCase::new(
            storage.clone(),
            Arc::new(SecureFileStorage::new()),
            extractor.clone(),
            Arc::new(MockEmbedder),
            documents.clone(),
            Arc::new(MockEmbeddingRepo),
            database,
        )
        .with_library_gc(Arc::new(gc));
        Self {
            dir,
            pool,
            documents,
            storage,
            intents,
            extractor,
            index_file: Arc::new(index_file),
        }
    }

    /// Save `text` in the user's file `name`, and the request to index it.
    fn write(&self, name: &str, text: &str) -> IndexFileRequestDto {
        let path = self.dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        IndexFileRequestDto {
            path: path.to_str().unwrap().to_string(),
            chunking_strategy: ChunkingStrategyDto::FixedSize { size: 512 },
            tags: None,
            metadata: None,
            space_id: None,
        }
    }

    async fn import(&self, name: &str, text: &str) -> String {
        let request = self.write(name, text);
        self.index_file.execute(request).await.unwrap().document_id
    }

    async fn update(&self, id: &str, name: &str, text: &str) -> Option<String> {
        let request = self.write(name, text);
        let updated = self.index_file.execute_new_version(id, request).await;
        updated.unwrap().map(|response| response.document_id)
    }

    /// Have `work` happen while the next file is being read.
    fn meanwhile(&self, work: impl Future<Output = ()> + Send + 'static) {
        *self.extractor.meanwhile.lock() = Some(work.boxed());
    }

    async fn document(&self, id: &str) -> Document {
        self.documents.find_by_id(id).await.unwrap().unwrap()
    }

    /// Every blob in the library belongs to a document, and nothing is left to
    /// clean up.
    async fn assert_tidy(&self) {
        let mut blobs = self.storage.list_hashes().await.unwrap();
        let mut used: Vec<String> = sqlx::query_scalar("SELECT DISTINCT checksum FROM documents")
            .fetch_all(&self.pool)
            .await
            .unwrap();
        blobs.sort();
        used.sort();
        assert_eq!(blobs, used);
        let pending = self.intents.pending(FileStore::Library).await.unwrap();
        assert!(pending.is_empty());
    }
}

#[tokio::test]
async fn an_edited_file_replaces_the_text_and_keeps_what_the_user_gave_the_document() {
    let library = Library::new().await;
    let id = library.import("notes.txt", "the first version").await;
    for sql in [
        "INSERT INTO tags (id, name) VALUES ('5f2b8c1e-3f0a-4c57-9d0e-7a1b6c2d4e8f', 'keep me')",
        "INSERT INTO document_tags (document_id, tag_id) SELECT id, '5f2b8c1e-3f0a-4c57-9d0e-7a1b6c2d4e8f' FROM documents",
        "UPDATE documents SET file_name = 'My notes.txt'",
    ] {
        sqlx::query(sql).execute(&library.pool).await.unwrap();
    }

    let updated = library.update(&id, "notes.txt", "the second version").await;

    assert_eq!(updated.as_ref(), Some(&id));
    let document = library.document(&id).await;
    assert_eq!(document.reading_text(), "the second version");
    assert_eq!(document.file_name(), "My notes.txt");
    assert_eq!(document.size_bytes(), 18);
    assert!(document.is_indexed());
    assert_eq!(
        std::fs::read_to_string(document.file_path()).unwrap(),
        "the second version"
    );
    assert_eq!(count(&library.pool, "documents").await, 1);
    assert_eq!(count(&library.pool, "document_tags").await, 1);
    assert_eq!(count(&library.pool, "text_embeddings").await, 1);
    library.assert_tidy().await;
}

/// The library already holds each text, copied from an older file, so the date
/// of its copy is wrong on every system.
#[tokio::test]
async fn a_document_has_the_date_its_own_file_was_last_modified() {
    let library = Library::new().await;
    let saved_on = |request: &IndexFileRequestDto, day: &str| {
        let date: chrono::DateTime<chrono::Utc> = format!("{day}T09:30:00Z").parse().unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(&request.path)
            .unwrap();
        file.set_modified(date.into()).unwrap();
        date
    };
    for text in ["the first version", "the second version"] {
        let older = library.write("older.txt", text);
        saved_on(&older, "2012-01-02");
        let copied = library.storage.import_file(older.path.as_ref()).await;
        assert!(copied.unwrap().created);
    }

    let first = library.write("notes.txt", "the first version");
    let written = saved_on(&first, "2019-03-04");
    let id = library.index_file.execute(first).await.unwrap().document_id;
    assert_eq!(library.document(&id).await.modified_at(), &written);

    let second = library.write("notes.txt", "the second version");
    let edited = saved_on(&second, "2021-05-06");
    let updated = library.index_file.execute_new_version(&id, second).await;
    assert_eq!(updated.unwrap().unwrap().document_id, id);
    assert_eq!(library.document(&id).await.modified_at(), &edited);
}

#[tokio::test]
async fn a_file_saved_without_a_change_is_left_as_it_is() {
    let library = Library::new().await;
    let id = library.import("notes.txt", "the same text").await;
    let before = library.document(&id).await;

    let updated = library.update(&id, "notes.txt", "the same text").await;

    assert_eq!(updated, Some(id.clone()));
    assert_eq!(
        library.document(&id).await.indexed_at(),
        before.indexed_at()
    );
    library.assert_tidy().await;
}

#[tokio::test]
async fn content_another_document_has_is_left_to_that_document() {
    let library = Library::new().await;
    let edited = library.import("a.txt", "a's own text").await;
    let other = library.import("b.txt", "b's text").await;

    let updated = library.update(&edited, "a.txt", "b's text").await;

    assert_eq!(updated, Some(other));
    let document = library.document(&edited).await;
    assert_eq!(document.reading_text(), "a's own text");
    library.assert_tidy().await;
}

#[tokio::test]
async fn a_removed_document_does_not_come_back() {
    let library = Library::new().await;
    let id = library.import("notes.txt", "the first version").await;
    library
        .documents
        .delete_and_release_blob(&id)
        .await
        .unwrap();

    assert_eq!(library.update(&id, "notes.txt", "an edit").await, None);

    assert_eq!(count(&library.pool, "documents").await, 0);
}

#[tokio::test]
async fn a_document_removed_while_its_new_version_is_read_does_not_come_back() {
    let library = Library::new().await;
    let id = library.import("notes.txt", "the first version").await;
    let (documents, removed) = (library.documents.clone(), id.clone());
    library.meanwhile(async move {
        let deleted = documents.delete_and_release_blob(&removed).await;
        deleted.unwrap();
    });

    assert_eq!(library.update(&id, "notes.txt", "an edit").await, None);

    assert_eq!(count(&library.pool, "documents").await, 0);
    assert_eq!(count(&library.pool, "text_chunks").await, 0);
    let blobs = library.storage.list_hashes().await.unwrap();
    assert_eq!(
        blobs.len(),
        1,
        "only the first version waits for its release"
    );
}

#[tokio::test]
async fn content_another_file_brings_while_it_is_read_is_left_to_that_file() {
    let library = Library::new().await;
    let edited = library.import("a.txt", "a's own text").await;
    let (index_file, other) = (
        library.index_file.clone(),
        library.write("b.txt", "new text"),
    );
    library.meanwhile(async move {
        index_file.execute(other).await.unwrap();
    });

    let updated = library.update(&edited, "a.txt", "new text").await.unwrap();

    assert_ne!(updated, edited);
    let other = library.document(&updated).await;
    assert_eq!(other.file_name(), "b.txt");
    let document = library.document(&edited).await;
    assert_eq!(document.reading_text(), "a's own text");
    assert_eq!(count(&library.pool, "documents").await, 2);
    library.assert_tidy().await;
}

#[tokio::test]
async fn a_private_attachment_with_the_new_content_stays_private_and_apart() {
    let library = Library::new().await;
    let id = library.import("notes.txt", "the first version").await;
    let request = library.write("attached.txt", "the second version");
    let attached = library
        .index_file
        .import(request, Destination::Conversation("chat"), &|| false)
        .await
        .unwrap();
    let ImportOutcome::Imported {
        document_id: attachment,
        ..
    } = attached
    else {
        panic!("the attachment is a document of its own");
    };

    let updated = library.update(&id, "notes.txt", "the second version").await;

    assert_eq!(updated.as_ref(), Some(&id));
    let document = library.document(&id).await;
    assert_eq!(document.reading_text(), "the second version");
    assert_ne!(
        document.file_path(),
        library.document(&attachment).await.file_path()
    );
    assert!(document.file_path().exists());
    let owners: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, owner_conversation_id FROM documents")
            .fetch_all(&library.pool)
            .await
            .unwrap();
    assert_eq!(owners.len(), 2);
    assert!(owners.contains(&(id, None)));
    assert!(owners.contains(&(attachment, Some("chat".into()))));
    library.assert_tidy().await;
}

/// An archived web page is stored outside the library, and a file saved from
/// it can hold the same bytes.
#[tokio::test]
async fn an_edit_never_replaces_a_document_that_is_not_a_library_copy() {
    let library = Library::new().await;
    let id = library.import("page.md", "a page").await;
    let archived = library.dir.path().join("web-archive/page.md");
    sqlx::query("UPDATE documents SET file_path = ?")
        .bind(archived.to_str().unwrap())
        .execute(&library.pool)
        .await
        .unwrap();

    let updated = library.update(&id, "page.md", "a page, with notes").await;

    assert_ne!(updated.unwrap(), id);
    let page = library.document(&id).await;
    assert_eq!(page.reading_text(), "a page");
    assert_eq!(page.file_path(), archived);
}
