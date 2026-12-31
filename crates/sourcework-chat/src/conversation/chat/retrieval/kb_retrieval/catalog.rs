//! The documents a turn may read, as its planner is shown them.

use std::collections::HashSet;

use tokio::sync::OnceCell;
use tracing::warn;

use crate::conversation::chat::ports::ChatRetrievalCatalog;
use sourcework_core::application::contracts::search::CorpusDocument;

/// The catalog of a turn's documents, read when something first asks for it.
///
/// Reading it takes longer the larger the library is, and most questions are
/// searched without it: only a request to read from the beginning, a question
/// about documents as wholes and the planner need to know every document.
pub(super) struct Catalog<'a> {
    repository: &'a dyn ChatRetrievalCatalog,
    allowed: &'a HashSet<String>,
    documents: OnceCell<Vec<CorpusDocument>>,
}

impl<'a> Catalog<'a> {
    pub(super) fn new(
        repository: &'a dyn ChatRetrievalCatalog,
        allowed: &'a HashSet<String>,
    ) -> Self {
        Self {
            repository,
            allowed,
            documents: OnceCell::new(),
        }
    }

    /// Every document in reading order, or none when they could not be read.
    pub(super) async fn documents(&self) -> &[CorpusDocument] {
        self.documents
            .get_or_init(|| async {
                self.repository
                    .retrieval_catalog(self.allowed)
                    .await
                    .unwrap_or_else(|error| {
                        warn!(%error, "Could not load retrieval catalog; searching request directly");
                        Vec::new()
                    })
            })
            .await
    }

    #[cfg(test)]
    pub(super) fn was_read(&self) -> bool {
        self.documents.initialized()
    }
}
