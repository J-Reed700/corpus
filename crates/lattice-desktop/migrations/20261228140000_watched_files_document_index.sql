-- An edited file looks up which other files became the same document.
CREATE INDEX idx_watched_files_document_id ON watched_files(document_id);
