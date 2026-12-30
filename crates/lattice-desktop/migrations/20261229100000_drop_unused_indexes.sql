-- No query looks a document or a passage up through any of these, but every
-- import and every change to a document's status had to keep them current.

-- documents. idx_documents_status_updated begins with the same column as
-- idx_documents_status and answers what that one could.
DROP INDEX idx_documents_access_count;
DROP INDEX idx_documents_canonical_url;
DROP INDEX idx_documents_category;
DROP INDEX idx_documents_category_quality;
DROP INDEX idx_documents_filename;
DROP INDEX idx_documents_language;
DROP INDEX idx_documents_last_accessed;
DROP INDEX idx_documents_quality_score;
DROP INDEX idx_documents_source_type;
DROP INDEX idx_documents_status;
DROP INDEX idx_documents_updated_desc;
DROP INDEX idx_documents_web;

-- text_chunks. idx_chunks_composite begins with the same column as
-- idx_chunks_document and idx_chunks_start_char, and serves the foreign key too.
DROP INDEX idx_chunks_content_length;
DROP INDEX idx_chunks_document;
DROP INDEX idx_chunks_start_char;
DROP INDEX idx_text_chunks_has_code;
DROP INDEX idx_text_chunks_language_code;
DROP INDEX idx_text_chunks_section;
DROP INDEX idx_text_chunks_word_count;

-- A search index of whole documents from before passages had their own. Nothing
-- fills it or reads it.
DROP TABLE documents_fts;
