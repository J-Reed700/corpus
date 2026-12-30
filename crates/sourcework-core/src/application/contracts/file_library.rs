//! File-library read models shared with command adapters.
use serde::{Deserialize, Serialize};

/// A folder the user asked Sourcework to watch.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IndexedFolder {
    /// The folder as the user chose it.
    pub path: String,
    /// Documents in the library that files in the folder became.
    pub document_count: i64,
    /// When the newest of them was indexed.
    pub last_indexed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IndexingActivity {
    pub id: String,
    pub action: String,
    pub file_path: String,
    pub status: String,
    pub timestamp: String,
    pub details: Option<String>,
}
