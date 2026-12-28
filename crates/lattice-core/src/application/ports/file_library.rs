use crate::application::contracts::file_library::{IndexedFolder, IndexingActivity};
use crate::shared::error::Result;

#[async_trait::async_trait]
pub trait FileLibraryPort: Send + Sync {
    /// The watched folders, in the order the user added them.
    async fn indexed_folders(&self) -> Result<Vec<IndexedFolder>>;
    /// The ids of the documents that files in `folder` became.
    async fn folder_documents(&self, folder: &str) -> Result<Vec<String>>;
    async fn indexing_activities(&self, limit: usize) -> Result<Vec<IndexingActivity>>;
}
