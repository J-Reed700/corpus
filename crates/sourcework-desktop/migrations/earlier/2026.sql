-- The migrations of 2026, from when the app was called Lattice.
--
-- Only a library that already has some of them runs these: it applies the ones it
-- lacks, in this order, and from then on counts as made by the first file of the
-- folder above. A new library starts with that file and never reads this one.
--
-- Each part begins after a blank line and its name. Libraries record its checksum, so
-- never edit this file or add to it.

-- migration: 20260916000000_init_schema
-- Lattice canonical schema.
--
-- This single migration replaces the 28-file historical chain that ran from
-- 20250101000000 through 20260916020000. Lattice is pre-release with no legacy
-- database support, so the chain's data-repair steps (backfills, timestamp
-- normalizations, "purge legacy" deletes, table rename dances) have no fresh
-- database to repair and are deliberately absent. What remains is the schema
-- those migrations converged on, plus the seed rows they installed.
--
-- PRAGMAs (foreign_keys, journal_mode, synchronous, ...) are applied by the
-- connection layer, not here, to avoid transaction issues.

-- =====================================================================
-- Documents and chunks
-- =====================================================================

CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    file_path TEXT NOT NULL UNIQUE,
    file_name TEXT NOT NULL,
    file_type TEXT,
    mime_type TEXT,
    size_bytes INTEGER NOT NULL,
    modified_at TEXT NOT NULL,
    indexed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    checksum TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    source_type TEXT DEFAULT 'local' CHECK(source_type IN ('local', 'web')),
    canonical_url TEXT,
    site_name TEXT,
    favicon_url TEXT,
    reading_time_minutes INTEGER,
    web_author TEXT,
    published_at TEXT,
    web_description TEXT,
    web_keywords TEXT,
    web_language TEXT,
    language TEXT DEFAULT 'unknown',
    category TEXT DEFAULT 'uncategorized',
    quality_score REAL DEFAULT 0.5 CHECK(quality_score >= 0.0 AND quality_score <= 1.0),
    access_count INTEGER DEFAULT 0,
    last_accessed_at INTEGER,
    word_count INTEGER DEFAULT 0,
    source_context TEXT CHECK(source_context IS NULL OR json_valid(source_context))
);

CREATE TABLE IF NOT EXISTS text_chunks (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    content TEXT NOT NULL,
    contextualized_content TEXT,
    context_prefix TEXT,
    chunk_index INTEGER NOT NULL,
    start_char INTEGER,
    end_char INTEGER,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    language TEXT DEFAULT 'unknown',
    token_count INTEGER DEFAULT 0,
    word_count INTEGER DEFAULT 0,
    has_code BOOLEAN DEFAULT 0,
    section TEXT,
    page_number INTEGER CHECK(page_number IS NULL OR page_number > 0),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS text_embeddings (
    id TEXT PRIMARY KEY,
    chunk_id TEXT NOT NULL,
    embedding BLOB NOT NULL,
    model_name TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (chunk_id) REFERENCES text_chunks(id) ON DELETE CASCADE
);

-- Vectors prepared for a model that is not the one the library was indexed
-- with. Declared here (rather than only in `embedding::generation::ensure_schema`,
-- which still creates it for in-memory test databases) so the triggers below
-- can reference it.
CREATE TABLE IF NOT EXISTS embedding_generation_vectors (
    model_identity TEXT NOT NULL,
    chunk_id TEXT NOT NULL REFERENCES text_chunks(id) ON DELETE CASCADE,
    content_hash TEXT NOT NULL,
    embedding BLOB NOT NULL,
    dimension INTEGER NOT NULL,
    PRIMARY KEY(model_identity, chunk_id)
);

-- =====================================================================
-- VECTOR INDEX FRESHNESS
-- =====================================================================
-- The HNSW vector index lives in a file outside SQLite and is rebuilt from
-- these tables whenever the two can have drifted apart. Reading every
-- embedding blob just to discover that nothing changed costs seconds at ten
-- thousand chunks and minutes at a million, so the index instead records the
-- counter below in its manifest and rebuilds only when the counter has moved.
--
-- Maintained by triggers rather than by the Rust write paths: a trigger fires
-- inside whatever transaction did the write, cannot be forgotten by a new
-- caller, and costs one row update on a single-row table.
CREATE TABLE IF NOT EXISTS vector_index_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    write_counter INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO vector_index_state (id, write_counter) VALUES (1, 0);

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_chunk_insert
AFTER INSERT ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_chunk_update
AFTER UPDATE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_chunk_delete
AFTER DELETE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_embedding_insert
AFTER INSERT ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_embedding_update
AFTER UPDATE ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_embedding_delete
AFTER DELETE ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_generation_insert
AFTER INSERT ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_generation_update
AFTER UPDATE ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_vector_index_state_generation_delete
AFTER DELETE ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TABLE IF NOT EXISTS image_embeddings (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    embedding BLOB NOT NULL,
    model_name TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS image_metadata (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    width INTEGER,
    height INTEGER,
    format TEXT,
    has_exif BOOLEAN DEFAULT FALSE,
    exif_data TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);

-- =====================================================================
-- Tags and mentions
-- =====================================================================

CREATE TABLE IF NOT EXISTS tags (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color TEXT NOT NULL DEFAULT '#6366f1',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS document_tags (
    document_id TEXT NOT NULL,
    tag_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (document_id, tag_id),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (tag_id) REFERENCES tags(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS mentions (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    type TEXT NOT NULL CHECK(type IN ('person', 'concept', 'wikilink')),
    metadata TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS document_mentions (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    mention_id TEXT NOT NULL,
    context TEXT,
    position INTEGER,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (mention_id) REFERENCES mentions(id) ON DELETE CASCADE
);

-- =====================================================================
-- File storage
-- =====================================================================

CREATE TABLE IF NOT EXISTS watch_folders (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    recursive BOOLEAN NOT NULL DEFAULT TRUE,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_scan TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- =====================================================================
-- Full-text search over chunks (the index every search query reads)
-- =====================================================================

CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
    chunk_id UNINDEXED,
    content,
    tokenize='porter unicode61 remove_diacritics 2'
);

-- The same text, tokenized as overlapping 3-character windows.
--
-- `unicode61` splits on whitespace and punctuation, which Japanese and Chinese
-- do not use between words: it indexes a whole run of Han or Kana as one token,
-- so a query for a few characters of a long run matches nothing at all. FTS5's
-- built-in trigram tokenizer is the standard answer. It is only consulted for a
-- query that actually contains CJK (see `search::engine::fts_query`), and it
-- costs roughly the content size again in index pages.
CREATE VIRTUAL TABLE IF NOT EXISTS chunks_trigram USING fts5(
    chunk_id UNINDEXED,
    content,
    tokenize='trigram'
);

-- Indexes the contextualized text when the chunker produced one, else the raw
-- chunk body. Both chunk indexes are written together: a query that reaches
-- only one of them must not see a different corpus.
CREATE TRIGGER chunks_fts_insert AFTER INSERT ON text_chunks BEGIN
  INSERT INTO chunks_fts(chunk_id, content) VALUES(new.id, COALESCE(new.contextualized_content, new.content));
  INSERT INTO chunks_trigram(chunk_id, content) VALUES(new.id, COALESCE(new.contextualized_content, new.content));
END;

CREATE TRIGGER chunks_fts_update AFTER UPDATE ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE chunk_id = old.id;
  DELETE FROM chunks_trigram WHERE chunk_id = old.id;
  INSERT INTO chunks_fts(chunk_id, content) VALUES(new.id, COALESCE(new.contextualized_content, new.content));
  INSERT INTO chunks_trigram(chunk_id, content) VALUES(new.id, COALESCE(new.contextualized_content, new.content));
END;

CREATE TRIGGER chunks_fts_delete
AFTER DELETE ON text_chunks
BEGIN
    DELETE FROM chunks_fts WHERE chunk_id = old.id;
    DELETE FROM chunks_trigram WHERE chunk_id = old.id;
END;

-- Legacy document-level FTS5 table. No search path reads it; it is retained
-- because maintenance callers (rebuild_fts5_index, fts5_migration) still target
-- it by name. Deliberately has NO triggers: re-tokenizing a whole growing
-- document after every chunk insert held SQLite's single writer for minutes.
CREATE VIRTUAL TABLE documents_fts USING fts5(
    document_id UNINDEXED,
    content,
    tokenize='porter unicode61 remove_diacritics 2'
);

-- =====================================================================
-- Favorites and recents
-- =====================================================================

CREATE TABLE IF NOT EXISTS favorites (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL UNIQUE,
    added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS recent_documents (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL UNIQUE,
    last_accessed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    access_count INTEGER NOT NULL DEFAULT 1,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);

-- =====================================================================
-- Conversation spaces (standard spaces only; journals are separate)
-- =====================================================================

CREATE TABLE IF NOT EXISTS conversation_spaces (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    icon TEXT,
    accent_color TEXT,
    space_prompt TEXT,
    default_model_name TEXT,
    tool_preferences_json TEXT,
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Seed: the default space every conversation falls back to.
-- Timestamps use the RFC3339 form that ordered text columns are stored in.
INSERT OR IGNORE INTO conversation_spaces (
    id,
    name,
    description,
    sort_order,
    created_at,
    updated_at
) VALUES (
    'space_general',
    'General',
    'Default space for all conversations',
    0,
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
);

-- =====================================================================
-- Conversations
-- =====================================================================

CREATE TABLE IF NOT EXISTS conversations (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    model_name TEXT NOT NULL,
    system_prompt TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    message_count INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    space_id TEXT NOT NULL DEFAULT 'space_general',
    is_saved INTEGER NOT NULL DEFAULT 0 CHECK (is_saved IN (0, 1)),
    is_bookmarked INTEGER NOT NULL DEFAULT 0 CHECK (is_bookmarked IN (0, 1)),
    is_pinned INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0, 1)),
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    saved_at TEXT,
    bookmarked_at TEXT,
    pinned_at TEXT,
    archived_at TEXT,
    -- Where a branch came from, written by ConversationRepository::fork.
    -- Deliberately no foreign key: deleting the parent must not cascade the
    -- branch away with it, and a dangling id is a state the UI can render —
    -- it simply shows no lineage line.
    forked_from_conversation_id TEXT,
    forked_from_message_id TEXT,
    -- Next value for conversation_messages.sequence. Allocated inside the same
    -- transaction as the insert, so two concurrent appends cannot share one.
    next_message_sequence INTEGER NOT NULL DEFAULT 1,
    -- Bumped by trigger whenever this conversation's transcript changes in a
    -- way that affects context eligibility. Derived memory commits compare it,
    -- so a compaction cannot publish against a transcript that moved under it.
    -- A transaction inserting several messages bumps it more than once: no
    -- caller may assume an increment of exactly one.
    transcript_revision INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS conversation_messages (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('user', 'assistant', 'system')),
    content TEXT NOT NULL,
    tokens INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    metadata TEXT,
    status TEXT NOT NULL DEFAULT 'completed'
        CHECK(status IN ('pending', 'completed', 'failed', 'streaming', 'error')),
    -- Durable position in the conversation, allocated from
    -- conversations.next_message_sequence. Never reused after a delete.
    -- created_at ties at second resolution and message ids are random UUIDs,
    -- so neither is a usable order; rowid is not durable across a vacuum.
    -- Zero means "written by a path that predates memory" (fixtures, the
    -- conversation export scratch database) and is excluded from the unique
    -- index below rather than colliding.
    sequence INTEGER NOT NULL DEFAULT 0,
    -- 'sha256:<hex>' over the exact UTF-8 content, written with the row.
    -- Evidence spans carry the digest they were recorded against; a mismatch
    -- means the text moved and the span must stop resolving.
    content_digest TEXT NOT NULL DEFAULT '',
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS conversation_documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    chunk_id TEXT,
    relevance_score REAL,
    added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    UNIQUE(conversation_id, chunk_id)
);

CREATE TABLE IF NOT EXISTS conversation_summaries (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL UNIQUE,
    summary_text TEXT NOT NULL,
    up_to_message_id TEXT NOT NULL,
    original_message_count INTEGER NOT NULL CHECK(original_message_count > 0),
    original_tokens INTEGER NOT NULL CHECK(original_tokens > 0),
    summary_tokens INTEGER NOT NULL CHECK(summary_tokens > 0),
    compression_ratio REAL NOT NULL CHECK(compression_ratio > 0.0 AND compression_ratio <= 1.0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    -- The memory revision this summary was generated alongside. A reader must
    -- never pair the summary from one revision with the ledger from another.
    memory_revision INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY (up_to_message_id) REFERENCES conversation_messages(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS conversation_memory_vectors (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    message_id TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK(role IN ('user', 'assistant', 'system')),
    content TEXT NOT NULL,
    embedding BLOB NOT NULL,
    dimension INTEGER NOT NULL CHECK(dimension > 0),
    embedding_model TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY (message_id) REFERENCES conversation_messages(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS conversation_message_bookmarks (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    title TEXT,
    note TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY (message_id) REFERENCES conversation_messages(id) ON DELETE CASCADE,
    UNIQUE (conversation_id, message_id)
);

CREATE TABLE IF NOT EXISTS conversation_web_sources (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    url TEXT NOT NULL,
    normalized_url TEXT NOT NULL,
    title TEXT,
    excerpt TEXT,
    relevance_score REAL,
    added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    UNIQUE (conversation_id, normalized_url)
);

-- A conversation must always belong to an existing standard space.
CREATE TRIGGER IF NOT EXISTS trg_conversations_require_valid_space_insert
BEFORE INSERT ON conversations
WHEN NOT EXISTS (
    SELECT 1
    FROM conversation_spaces s
    WHERE s.id = NEW.space_id
)
BEGIN
    SELECT RAISE(ABORT, 'conversation must belong to an existing space');
END;

CREATE TRIGGER IF NOT EXISTS trg_conversations_require_valid_space_update
BEFORE UPDATE OF space_id ON conversations
WHEN NOT EXISTS (
    SELECT 1
    FROM conversation_spaces s
    WHERE s.id = NEW.space_id
)
BEGIN
    SELECT RAISE(ABORT, 'conversation must belong to an existing space');
END;

-- =====================================================================
-- Bounded conversation memory
--
-- Design: docs/design/2026-09-19-conversation-memory.md
--
-- Durable, source-backed memory so a long conversation survives repeated
-- compaction without the summary becoming the only record of what the user
-- asked for. Quotations are NOT stored here: an evidence row is a byte range
-- plus the digest the source had when it was recorded, and the text is
-- resolved from conversation_messages on read. That is what makes deleting a
-- message delete its quotation everywhere, including from derived memory.
-- =====================================================================

-- One row per conversation. Absent means nothing has been extracted yet,
-- which is not the same as "extracted and found nothing".
CREATE TABLE IF NOT EXISTS conversation_memory_state (
    conversation_id TEXT PRIMARY KEY,
    -- Layout version. An unrecognized value forces a rebuild; it is never
    -- parsed as empty memory, which would silently drop every constraint a
    -- newer build recorded.
    schema_version INTEGER NOT NULL DEFAULT 1,
    memory_revision INTEGER NOT NULL DEFAULT 0,
    -- conversations.transcript_revision at the last successful build.
    source_transcript_revision INTEGER NOT NULL DEFAULT 0,
    -- Every eligible message at or below this sequence has been submitted for
    -- extraction. A watermark records processing, not comprehension.
    processed_through_sequence INTEGER NOT NULL DEFAULT 0,
    validity TEXT NOT NULL DEFAULT 'ready'
        CHECK(validity IN ('ready', 'rebuild_required')),
    -- A stable code. Never raw transcript text: this row is read by logs.
    last_error_code TEXT,
    extractor_model_identity TEXT,
    extractor_prompt_version TEXT,
    validator_version TEXT,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS conversation_memory_items (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN (
        'constraint', 'goal', 'decision', 'user_fact',
        'preference', 'open_question', 'unresolved_change')),
    state TEXT NOT NULL DEFAULT 'active'
        CHECK(state IN ('active', 'superseded', 'resolved')),
    -- Generated text for search and display. Renderers mark it as a label so
    -- it cannot be mistaken for something the user wrote.
    label TEXT NOT NULL,
    created_at_sequence INTEGER NOT NULL,
    changed_at_sequence INTEGER NOT NULL,
    superseded_by TEXT,
    revision INTEGER NOT NULL DEFAULT 0,
    review TEXT NOT NULL DEFAULT 'supported'
        CHECK(review IN ('supported', 'ambiguous')),
    -- JSON array of memory ids only, never memory text. Bounded and validated
    -- in Rust inside the same transaction that writes it.
    related_item_ids TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    -- A replacement that is deleted leaves the pointer null rather than taking
    -- the item it replaced with it.
    FOREIGN KEY (superseded_by) REFERENCES conversation_memory_items(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS conversation_memory_evidence (
    item_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    message_id TEXT NOT NULL,
    -- Denormalized from the message so ordering and role rules need no join.
    -- Both are re-derived on rebuild; neither is authority over the message.
    sequence INTEGER NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('user', 'assistant', 'system')),
    start_byte INTEGER NOT NULL CHECK(start_byte >= 0),
    end_byte INTEGER NOT NULL,
    content_digest TEXT NOT NULL,
    purpose TEXT NOT NULL CHECK(purpose IN ('assertion', 'antecedent', 'transition')),
    PRIMARY KEY (item_id, ordinal),
    CHECK (end_byte > start_byte),
    FOREIGN KEY (item_id) REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    -- Deleting the source deletes the span. There is no cached copy of the
    -- text to fall back to, which is the point.
    FOREIGN KEY (message_id) REFERENCES conversation_messages(id) ON DELETE CASCADE
);

-- Metadata-only transition log. Deliberately holds no quotations: this table
-- is the one most likely to be read in bulk by diagnostics.
CREATE TABLE IF NOT EXISTS conversation_memory_events (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    -- Idempotency key. A retried commit finds its own row and returns.
    operation_id TEXT NOT NULL,
    memory_revision INTEGER NOT NULL,
    operation TEXT NOT NULL,
    item_ids TEXT NOT NULL DEFAULT '[]',
    source_message_ids TEXT NOT NULL DEFAULT '[]',
    extractor_model_identity TEXT,
    extractor_prompt_version TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    UNIQUE (conversation_id, operation_id)
);

-- Sequence uniqueness, excluding the zero placeholder used by paths that do
-- not allocate one. A real sequence is always positive.
CREATE UNIQUE INDEX IF NOT EXISTS idx_conversation_messages_sequence
    ON conversation_messages(conversation_id, sequence) WHERE sequence > 0;

CREATE INDEX IF NOT EXISTS idx_conversation_memory_items_active
    ON conversation_memory_items(conversation_id, state, kind);
CREATE INDEX IF NOT EXISTS idx_conversation_memory_evidence_message
    ON conversation_memory_evidence(message_id);
CREATE INDEX IF NOT EXISTS idx_conversation_memory_events_revision
    ON conversation_memory_events(conversation_id, memory_revision DESC);

-- ---------------------------------------------------------------------
-- Transcript revision
--
-- Centralized here rather than remembered at each call site: turn completion,
-- forks, imports, fixtures and direct repository writes all go through the
-- same statements, and one forgotten increment is a compaction that publishes
-- against a transcript it never read.
-- ---------------------------------------------------------------------

CREATE TRIGGER IF NOT EXISTS trg_conversation_transcript_revision_ai
AFTER INSERT ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = NEW.conversation_id;
END;

-- Content, role and status all change what a context window may carry: a
-- failed assistant output stops being an answer that was returned.
CREATE TRIGGER IF NOT EXISTS trg_conversation_transcript_revision_au
AFTER UPDATE OF content, role, status ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = NEW.conversation_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_transcript_revision_ad
AFTER DELETE ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = OLD.conversation_id;
END;

-- ---------------------------------------------------------------------
-- Derived-memory invalidation
--
-- An append never invalidates anything. A rewrite of existing source does:
-- an old summary that repeats a deleted fact is exactly the failure this
-- design exists to prevent, and dependency-precise repair is far easier to
-- get subtly wrong than clearing and rebuilding.
--
-- These fire inside the caller's transaction, so a rewrite cannot commit with
-- stale memory still readable. The EXISTS guard skips the cascade from
-- DELETE FROM conversations, where there is nothing left to invalidate.
-- ---------------------------------------------------------------------

CREATE TRIGGER IF NOT EXISTS trg_conversation_memory_invalidate_au
AFTER UPDATE OF content, role ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = NEW.conversation_id)
BEGIN
    DELETE FROM conversation_memory_items WHERE conversation_id = NEW.conversation_id;
    DELETE FROM conversation_memory_events WHERE conversation_id = NEW.conversation_id;
    DELETE FROM conversation_summaries WHERE conversation_id = NEW.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (NEW.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_rewritten', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_rewritten',
        updated_at = CURRENT_TIMESTAMP;
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_memory_invalidate_ad
AFTER DELETE ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = OLD.conversation_id)
BEGIN
    DELETE FROM conversation_memory_items WHERE conversation_id = OLD.conversation_id;
    DELETE FROM conversation_memory_events WHERE conversation_id = OLD.conversation_id;
    DELETE FROM conversation_summaries WHERE conversation_id = OLD.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (OLD.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_deleted', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_deleted',
        updated_at = CURRENT_TIMESTAMP;
END;

-- Conversation vectors are derived from message text too, so an edit must not
-- leave an embedding of the old wording behind for optional recall to surface.
CREATE TRIGGER IF NOT EXISTS trg_conversation_memory_vectors_invalidate_au
AFTER UPDATE OF content ON conversation_messages
BEGIN
    DELETE FROM conversation_memory_vectors WHERE message_id = NEW.id;
END;

-- =====================================================================
-- Conversation Spotlight search index
-- =====================================================================

CREATE VIRTUAL TABLE IF NOT EXISTS conversation_search_fts USING fts5(
    conversation_id UNINDEXED,
    message_id UNINDEXED,
    source UNINDEXED,
    content,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_conversation_ai
AFTER INSERT ON conversations
BEGIN
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (new.id, NULL, 'title', COALESCE(new.title, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_conversation_au
AFTER UPDATE OF title ON conversations
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.id AND source = 'title';
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (new.id, NULL, 'title', COALESCE(new.title, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_conversation_ad
AFTER DELETE ON conversations
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_message_ai
AFTER INSERT ON conversation_messages
BEGIN
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (new.conversation_id, new.id, 'message', COALESCE(new.content, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_message_au
AFTER UPDATE OF content ON conversation_messages
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.conversation_id AND message_id = old.id AND source = 'message';
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (new.conversation_id, new.id, 'message', COALESCE(new.content, ''));
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_message_ad
AFTER DELETE ON conversation_messages
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.conversation_id AND message_id = old.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_bookmark_ai
AFTER INSERT ON conversation_message_bookmarks
BEGIN
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (
        new.conversation_id,
        new.message_id,
        'bookmark',
        TRIM(COALESCE(new.title, '') || ' ' || COALESCE(new.note, ''))
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_bookmark_au
AFTER UPDATE OF title, note ON conversation_message_bookmarks
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.conversation_id AND message_id = old.message_id AND source = 'bookmark';
    INSERT INTO conversation_search_fts (conversation_id, message_id, source, content)
    VALUES (
        new.conversation_id,
        new.message_id,
        'bookmark',
        TRIM(COALESCE(new.title, '') || ' ' || COALESCE(new.note, ''))
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_search_fts_bookmark_ad
AFTER DELETE ON conversation_message_bookmarks
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = old.conversation_id AND message_id = old.message_id AND source = 'bookmark';
END;

-- =====================================================================
-- Space membership and collaborators
-- =====================================================================

CREATE TABLE IF NOT EXISTS document_space_memberships (
    document_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (document_id, space_id),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (space_id) REFERENCES conversation_spaces(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS collaborator_profiles (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    email TEXT,
    avatar_url TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS conversation_space_members (
    space_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (space_id, member_id),
    FOREIGN KEY (space_id) REFERENCES conversation_spaces(id) ON DELETE CASCADE,
    FOREIGN KEY (member_id) REFERENCES collaborator_profiles(id) ON DELETE CASCADE
);

-- Seed: local-first baseline actor used until full auth/identity arrives.
INSERT OR IGNORE INTO collaborator_profiles (
    id,
    display_name,
    email,
    avatar_url,
    created_at,
    updated_at
) VALUES (
    'member_local_owner',
    'Local Owner',
    NULL,
    NULL,
    CURRENT_TIMESTAMP,
    CURRENT_TIMESTAMP
);

-- Seed: every space has an owner.
INSERT OR IGNORE INTO conversation_space_members (space_id, member_id, role)
SELECT id, 'member_local_owner', 'owner'
FROM conversation_spaces;

-- =====================================================================
-- Journals (a separate overlay; journals never own conversations)
-- =====================================================================

CREATE TABLE IF NOT EXISTS journals (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    icon TEXT,
    accent_color TEXT,
    space_prompt TEXT,
    default_model_name TEXT,
    tool_preferences_json TEXT,
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS journal_conversation_entries (
    journal_space_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (journal_space_id, conversation_id),
    FOREIGN KEY (journal_space_id) REFERENCES journals(id) ON DELETE CASCADE,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);

-- =====================================================================
-- Daily notes workspace
-- =====================================================================

CREATE TABLE IF NOT EXISTS daily_notes_workspace (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    -- The journal that owns this page. NULL means unfiled: quick captures and
    -- vault imports arrive with no journal context and belong to none. A page
    -- created inside a journal is owned by it and dies with it.
    journal_id TEXT REFERENCES journals(id) ON DELETE CASCADE,
    content TEXT NOT NULL DEFAULT '',
    linked_document_ids TEXT NOT NULL DEFAULT '[]',
    linked_conversation_ids TEXT NOT NULL DEFAULT '[]',
    highlights_json TEXT NOT NULL DEFAULT '[]',
    sticky_notes_json TEXT NOT NULL DEFAULT '[]',
    conversation_snapshots_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_daily_notes_workspace_journal
    ON daily_notes_workspace(journal_id, updated_at DESC);

-- =====================================================================
-- Batch jobs and web assets
-- =====================================================================

CREATE TABLE IF NOT EXISTS batch_jobs (
    id TEXT PRIMARY KEY,
    job_type TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending', 'running', 'completed', 'failed', 'cancelled')),
    total_items INTEGER NOT NULL,
    completed_items INTEGER NOT NULL DEFAULT 0,
    failed_items INTEGER NOT NULL DEFAULT 0,
    progress REAL NOT NULL DEFAULT 0.0,
    options TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    started_at TEXT,
    completed_at TEXT,
    error_message TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS batch_job_items (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL,
    item_url TEXT NOT NULL,
    document_id TEXT,
    status TEXT NOT NULL CHECK(status IN ('pending', 'processing', 'completed', 'failed', 'cancelled')),
    error_message TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    processed_at TEXT,
    FOREIGN KEY (job_id) REFERENCES batch_jobs(id) ON DELETE CASCADE,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE SET NULL
) STRICT;

CREATE TABLE IF NOT EXISTS web_assets (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    url TEXT NOT NULL,
    local_path TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    checksum TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
) STRICT;

-- =====================================================================
-- Model registry and downloads
-- =====================================================================

-- `storage_kind` is the discriminator that makes invalid location shapes
-- unrepresentable: a weight file, a model directory, or no on-disk artifact at
-- all (Ollama, where `storage_path` stays NULL).
CREATE TABLE IF NOT EXISTS models (
    id TEXT PRIMARY KEY,
    model_name TEXT NOT NULL,
    model_id TEXT NOT NULL UNIQUE,
    description TEXT,
    base_path TEXT,
    total_size_bytes INTEGER NOT NULL DEFAULT 0,
    model_type TEXT NOT NULL CHECK(model_type IN ('chat', 'embedding', 'qa', 'multi_modal', 'custom', 'ocr', 'unknown')),
    architecture TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'downloading', 'completed', 'failed', 'verified')),
    downloaded_at TEXT,
    last_used_at TEXT,
    use_count INTEGER NOT NULL DEFAULT 0,
    is_active_for_chat INTEGER NOT NULL DEFAULT 0 CHECK (is_active_for_chat IN (0, 1)),
    is_active_for_embedding INTEGER NOT NULL DEFAULT 0 CHECK (is_active_for_embedding IN (0, 1)),
    metadata TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    backend TEXT NOT NULL DEFAULT 'local'
        CHECK (backend IN ('local', 'ollama')),
    is_active_for_utility INTEGER NOT NULL DEFAULT 0
        CHECK (is_active_for_utility IN (0, 1)),
    storage_kind TEXT NOT NULL DEFAULT 'local_file'
        CHECK (storage_kind IN ('local_file', 'local_dir', 'remote_ollama')),
    storage_path TEXT,
    -- Content identity of the embedding artifacts, recorded on activation so
    -- launch never rehashes model files. `sha256:` + 64 lowercase hex. The
    -- type and byte-length terms reject blobs and embedded NULs, which the
    -- character length and GLOB alone let through.
    embedding_artifact_identity TEXT
        CHECK (embedding_artifact_identity IS NULL
               OR (typeof(embedding_artifact_identity) = 'text'
                   AND length(embedding_artifact_identity) = 71
                   AND length(CAST(embedding_artifact_identity AS BLOB)) = 71
                   AND embedding_artifact_identity GLOB 'sha256:[0-9a-f]*'
                   AND substr(embedding_artifact_identity, 8) NOT GLOB '*[^0-9a-f]*')),
    -- Launch reads the identity instead of hashing, so a local model can only
    -- be the active embedding model once its identity is on the row.
    CHECK (is_active_for_embedding = 0
           OR storage_kind = 'remote_ollama'
           OR embedding_artifact_identity IS NOT NULL)
);

CREATE TABLE IF NOT EXISTS model_files (
    id TEXT PRIMARY KEY,
    model_id TEXT NOT NULL,
    file_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    relative_path TEXT,
    size_bytes INTEGER NOT NULL,
    downloaded_bytes INTEGER DEFAULT 0,
    checksum_sha256 TEXT,
    checksum TEXT,
    download_url TEXT,
    status TEXT NOT NULL CHECK(status IN ('pending', 'downloading', 'completed', 'failed', 'verified')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    downloaded_at TEXT,
    FOREIGN KEY (model_id) REFERENCES models(model_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS download_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    url TEXT NOT NULL,
    destination TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('pending', 'downloading', 'paused', 'completed', 'failed', 'cancelled')),
    bytes_downloaded INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER,
    bytes_per_second REAL NOT NULL DEFAULT 0.0,
    checksum_algorithm TEXT CHECK(checksum_algorithm IN ('sha256', 'md5')),
    checksum_value TEXT,
    error_message TEXT,
    retry_count INTEGER NOT NULL DEFAULT 0,
    max_retries INTEGER NOT NULL DEFAULT 3,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    started_at TEXT,
    completed_at TEXT,
    model_name TEXT,
    model_id TEXT,
    model_file_name TEXT
);

-- One active model per role slot.
CREATE TRIGGER IF NOT EXISTS ensure_single_active_chat_model
    BEFORE UPDATE OF is_active_for_chat ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_chat = 1
BEGIN
    UPDATE models SET is_active_for_chat = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS ensure_single_active_embedding_model
    BEFORE UPDATE OF is_active_for_embedding ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_embedding = 1
BEGIN
    UPDATE models SET is_active_for_embedding = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS ensure_single_active_utility_model
    BEFORE UPDATE OF is_active_for_utility ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_utility = 1
BEGIN
    UPDATE models SET is_active_for_utility = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS cleanup_download_sessions_after_model_delete
AFTER DELETE ON models
FOR EACH ROW
WHEN OLD.model_id IS NOT NULL
BEGIN
    DELETE FROM download_sessions
    WHERE model_id = OLD.model_id;
END;

-- Seed: the synthetic Ollama-server row. `model_id` is stable and immutable so
-- every run finds the same row; the AI Models tab toggles its role flags, while
-- the actual model tags live in LLM settings.
INSERT OR IGNORE INTO models (
    id,
    model_name,
    model_id,
    base_path,
    total_size_bytes,
    status,
    model_type,
    architecture,
    downloaded_at,
    last_used_at,
    use_count,
    is_active_for_chat,
    is_active_for_embedding,
    is_active_for_utility,
    backend,
    storage_kind,
    storage_path,
    metadata
)
VALUES (
    '__ollama_server__',
    'Ollama Server',
    '__ollama_server__',
    '',
    0,
    'completed',
    'chat',
    'ollama',
    CURRENT_TIMESTAMP,
    NULL,
    0,
    0,
    0,
    0,
    'ollama',
    'remote_ollama',
    NULL,
    '{"synthetic":true,"source":"ollama_server_row"}'
);

-- =====================================================================
-- Corpus-shape clustering overlay (derived; safe to regenerate)
-- =====================================================================

CREATE TABLE IF NOT EXISTS cluster_runs (
    id TEXT PRIMARY KEY,
    ran_at TEXT NOT NULL,
    doc_count INTEGER NOT NULL,
    cluster_count INTEGER NOT NULL,
    noise_count INTEGER NOT NULL,
    params_hash TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    llm_calls INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS clusters (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES cluster_runs(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    description TEXT,
    member_count INTEGER NOT NULL,
    centroid BLOB NOT NULL,
    fingerprint TEXT NOT NULL,
    label_source TEXT NOT NULL,
    inherited_from_cluster_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cluster_members (
    cluster_id TEXT NOT NULL REFERENCES clusters(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL,
    membership_probability REAL NOT NULL,
    is_representative INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cluster_id, document_id)
);

-- =====================================================================
-- Chat starters, references, study
-- =====================================================================

-- Cache only: one row per corpus fingerprint.
CREATE TABLE IF NOT EXISTS chat_starter_cache (
    fingerprint TEXT PRIMARY KEY,
    starters_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

-- A saved excerpt from a document, with enough locator information to reopen
-- the source at the right place. `document_id` is intentionally NOT a foreign
-- key: a reference outlives the removal of a document from the index.
CREATE TABLE IF NOT EXISTS passage_references (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    chunk_id TEXT,
    file_path TEXT NOT NULL,
    file_name TEXT NOT NULL,
    locator TEXT,
    text TEXT NOT NULL,
    title TEXT,
    note TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE study_decks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    focus TEXT NOT NULL,
    study_goal TEXT NOT NULL DEFAULT '',
    model_name TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE study_cards (
    id TEXT PRIMARY KEY,
    deck_id TEXT NOT NULL REFERENCES study_decks(id) ON DELETE CASCADE,
    question TEXT NOT NULL,
    answer TEXT NOT NULL,
    options_json TEXT NOT NULL,
    correct_index INTEGER NOT NULL CHECK(correct_index BETWEEN 0 AND 4),
    explanation TEXT NOT NULL,
    source_json TEXT NOT NULL,
    topic TEXT NOT NULL,
    due_at INTEGER NOT NULL,
    interval_days INTEGER NOT NULL DEFAULT 0,
    review_count INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE study_reviews (
    id TEXT PRIMARY KEY,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    reviewed_at INTEGER NOT NULL,
    rating TEXT NOT NULL CHECK(rating IN ('again','hard','good','easy')),
    mode TEXT NOT NULL CHECK(mode IN ('flashcard','quiz')),
    correct INTEGER,
    selected_option INTEGER
) STRICT;

-- =====================================================================
-- Learned sparse retrieval and summary overlays
-- =====================================================================

-- Per-chunk term weights from a model's sparse head. Term ids are positions in
-- one model's tokenizer vocabulary, so every read filters on `model_identity`.
CREATE TABLE IF NOT EXISTS chunk_sparse_terms (
    chunk_id TEXT NOT NULL REFERENCES text_chunks(id) ON DELETE CASCADE,
    model_identity TEXT NOT NULL,
    term_id INTEGER NOT NULL,
    weight REAL NOT NULL,
    PRIMARY KEY (chunk_id, model_identity, term_id)
);

-- RAPTOR-lite collection-level summary overlay: one short summary per document
-- plus one per top-level section, embedded into their own vector index.
CREATE TABLE IF NOT EXISTS document_summaries (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    section TEXT,
    level TEXT NOT NULL CHECK(level IN ('document', 'section')),
    summary_text TEXT NOT NULL,
    model_identity TEXT NOT NULL,
    created_at TEXT NOT NULL
);

-- =====================================================================
-- Schema version tracking
-- =====================================================================

CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL DEFAULT (unixepoch()),
    description TEXT
);

INSERT OR REPLACE INTO schema_version (version, description)
VALUES (16, 'Unified schema with conversations, model downloads, and memory vectors');

-- =====================================================================
-- Indexes
-- =====================================================================

-- Documents
CREATE INDEX IF NOT EXISTS idx_documents_file_path ON documents(file_path);
CREATE INDEX IF NOT EXISTS idx_documents_filename ON documents(file_name);
CREATE INDEX IF NOT EXISTS idx_documents_status ON documents(status);
CREATE INDEX IF NOT EXISTS idx_documents_checksum ON documents(checksum);
CREATE INDEX IF NOT EXISTS idx_documents_updated_desc ON documents(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_documents_indexed ON documents(indexed_at DESC);
CREATE INDEX IF NOT EXISTS idx_documents_status_updated ON documents(status, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_documents_source_type ON documents(source_type);
CREATE INDEX IF NOT EXISTS idx_documents_canonical_url ON documents(canonical_url) WHERE canonical_url IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_documents_web ON documents(source_type, indexed_at DESC) WHERE source_type = 'web';
CREATE INDEX IF NOT EXISTS idx_documents_language ON documents(language);
CREATE INDEX IF NOT EXISTS idx_documents_category ON documents(category);
CREATE INDEX IF NOT EXISTS idx_documents_quality_score ON documents(quality_score DESC);
CREATE INDEX IF NOT EXISTS idx_documents_access_count ON documents(access_count DESC);
CREATE INDEX IF NOT EXISTS idx_documents_last_accessed ON documents(last_accessed_at DESC);
CREATE INDEX IF NOT EXISTS idx_documents_category_quality ON documents(category, quality_score DESC);
CREATE INDEX IF NOT EXISTS idx_document_source_group ON documents(json_extract(source_context, '$.group.id'));

-- Chunks
CREATE INDEX IF NOT EXISTS idx_chunks_document ON text_chunks(document_id);
CREATE INDEX IF NOT EXISTS idx_chunks_composite ON text_chunks(document_id, chunk_index);
CREATE INDEX IF NOT EXISTS idx_chunks_content_length ON text_chunks(length(content));
CREATE INDEX IF NOT EXISTS idx_chunks_start_char ON text_chunks(document_id, start_char);
CREATE INDEX IF NOT EXISTS idx_text_chunks_has_code ON text_chunks(has_code);
CREATE INDEX IF NOT EXISTS idx_text_chunks_word_count ON text_chunks(word_count);
CREATE INDEX IF NOT EXISTS idx_text_chunks_section ON text_chunks(section);
CREATE INDEX IF NOT EXISTS idx_text_chunks_language_code ON text_chunks(language, has_code);
CREATE INDEX IF NOT EXISTS idx_chunk_section_order ON text_chunks(document_id, section, chunk_index);

-- Embeddings
CREATE INDEX IF NOT EXISTS idx_embeddings_chunk ON text_embeddings(chunk_id);
CREATE INDEX IF NOT EXISTS idx_embeddings_chunk_model ON text_embeddings(chunk_id, model_name);
CREATE INDEX IF NOT EXISTS idx_image_embeddings_document ON image_embeddings(document_id);

-- Tags and mentions
CREATE INDEX IF NOT EXISTS idx_tags_name ON tags(name);
CREATE INDEX IF NOT EXISTS idx_tags_name_lower ON tags(LOWER(name));
CREATE INDEX IF NOT EXISTS idx_document_tags_document_id ON document_tags(document_id);
CREATE INDEX IF NOT EXISTS idx_document_tags_tag_id ON document_tags(tag_id);
CREATE INDEX IF NOT EXISTS idx_document_tags_composite ON document_tags(document_id, tag_id);
CREATE INDEX IF NOT EXISTS idx_mentions_name ON mentions(name);
CREATE INDEX IF NOT EXISTS idx_mentions_type ON mentions(type);
CREATE INDEX IF NOT EXISTS idx_mentions_type_name ON mentions(type, name);
CREATE INDEX IF NOT EXISTS idx_document_mentions_document_id ON document_mentions(document_id);
CREATE INDEX IF NOT EXISTS idx_document_mentions_mention_id ON document_mentions(mention_id);
CREATE INDEX IF NOT EXISTS idx_document_mentions_composite ON document_mentions(document_id, mention_id);

-- Watched folders
CREATE INDEX IF NOT EXISTS idx_watch_folders_path ON watch_folders(path);

-- Favorites and recents
CREATE INDEX IF NOT EXISTS idx_favorites_document_id ON favorites(document_id);
CREATE INDEX IF NOT EXISTS idx_favorites_added_at ON favorites(added_at DESC);
CREATE INDEX IF NOT EXISTS idx_recent_documents_document_id ON recent_documents(document_id);
CREATE INDEX IF NOT EXISTS idx_recent_documents_last_accessed ON recent_documents(last_accessed_at DESC);
CREATE INDEX IF NOT EXISTS idx_recent_documents_access_count ON recent_documents(access_count DESC);

-- Conversations and spaces
CREATE INDEX IF NOT EXISTS idx_conversation_messages_conversation_id ON conversation_messages(conversation_id, created_at);
CREATE INDEX IF NOT EXISTS idx_conversation_messages_role ON conversation_messages(role);
CREATE INDEX IF NOT EXISTS idx_conversation_messages_status ON conversation_messages(conversation_id, status);
CREATE INDEX IF NOT EXISTS idx_conversations_updated_at ON conversations(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_documents_conversation_id ON conversation_documents(conversation_id);
CREATE INDEX IF NOT EXISTS idx_conversation_documents_document_id ON conversation_documents(document_id);
CREATE INDEX IF NOT EXISTS idx_conversation_summaries_conversation_id ON conversation_summaries(conversation_id);
CREATE INDEX IF NOT EXISTS idx_conversation_summaries_created_at ON conversation_summaries(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_memory_vectors_conversation_id ON conversation_memory_vectors(conversation_id);
CREATE INDEX IF NOT EXISTS idx_conversation_memory_vectors_created_at ON conversation_memory_vectors(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_spaces_sort ON conversation_spaces(sort_order, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_spaces_archived ON conversation_spaces(is_archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversations_space_updated ON conversations(space_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversations_saved ON conversations(space_id, is_saved, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversations_bookmarked ON conversations(space_id, is_bookmarked, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversations_pinned ON conversations(space_id, is_pinned, pinned_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversations_archived ON conversations(space_id, is_archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_message_bookmarks_conversation ON conversation_message_bookmarks(conversation_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_message_bookmarks_message ON conversation_message_bookmarks(message_id);
CREATE INDEX IF NOT EXISTS idx_conversation_web_sources_conversation_added
    ON conversation_web_sources(conversation_id, added_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_web_sources_normalized_url
    ON conversation_web_sources(normalized_url);

-- Space membership and collaborators
CREATE INDEX IF NOT EXISTS idx_document_space_memberships_space_doc
    ON document_space_memberships (space_id, document_id);
CREATE INDEX IF NOT EXISTS idx_document_space_memberships_document_space
    ON document_space_memberships (document_id, space_id);
CREATE INDEX IF NOT EXISTS idx_collaborator_profiles_display_name
    ON collaborator_profiles(display_name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_conversation_space_members_space_role
    ON conversation_space_members(space_id, role);
CREATE INDEX IF NOT EXISTS idx_conversation_space_members_member_space
    ON conversation_space_members(member_id, space_id);

-- Journals
CREATE INDEX IF NOT EXISTS idx_journals_sort
    ON journals(sort_order, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_journals_archived
    ON journals(is_archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_journal_conversation_entries_space_created
    ON journal_conversation_entries (journal_space_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_journal_conversation_entries_conversation
    ON journal_conversation_entries (conversation_id, journal_space_id);

-- Daily notes
CREATE INDEX IF NOT EXISTS idx_daily_notes_workspace_updated_at
    ON daily_notes_workspace(updated_at DESC);

-- Batch jobs and web assets
CREATE INDEX IF NOT EXISTS idx_batch_jobs_status ON batch_jobs(status);
CREATE INDEX IF NOT EXISTS idx_batch_jobs_created_at ON batch_jobs(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_batch_jobs_type_status ON batch_jobs(job_type, status);
CREATE INDEX IF NOT EXISTS idx_batch_job_items_job_id ON batch_job_items(job_id);
CREATE INDEX IF NOT EXISTS idx_batch_job_items_status ON batch_job_items(status);
CREATE INDEX IF NOT EXISTS idx_batch_job_items_job_status ON batch_job_items(job_id, status);
CREATE INDEX IF NOT EXISTS idx_batch_job_items_document_id ON batch_job_items(document_id) WHERE document_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_web_assets_document_id ON web_assets(document_id);
CREATE INDEX IF NOT EXISTS idx_web_assets_checksum ON web_assets(checksum);
CREATE INDEX IF NOT EXISTS idx_web_assets_url ON web_assets(url);

-- Models and downloads
CREATE INDEX IF NOT EXISTS idx_models_model_id ON models(model_id);
CREATE INDEX IF NOT EXISTS idx_models_active_chat ON models(is_active_for_chat) WHERE is_active_for_chat = 1;
CREATE INDEX IF NOT EXISTS idx_models_active_embedding ON models(is_active_for_embedding) WHERE is_active_for_embedding = 1;
CREATE INDEX IF NOT EXISTS idx_models_active_utility
    ON models(is_active_for_utility) WHERE is_active_for_utility = 1;
CREATE INDEX IF NOT EXISTS idx_models_backend ON models(backend);
CREATE INDEX IF NOT EXISTS idx_model_files_model_id ON model_files(model_id);
CREATE INDEX IF NOT EXISTS idx_model_files_status ON model_files(status);
CREATE UNIQUE INDEX IF NOT EXISTS idx_model_files_unique ON model_files(model_id, file_name);
CREATE INDEX IF NOT EXISTS idx_download_sessions_state ON download_sessions(state);
CREATE INDEX IF NOT EXISTS idx_download_sessions_created_at ON download_sessions(created_at);
CREATE INDEX IF NOT EXISTS idx_download_sessions_url ON download_sessions(url);
CREATE INDEX IF NOT EXISTS idx_download_sessions_model_id ON download_sessions(model_id);

-- Clustering overlay
CREATE INDEX IF NOT EXISTS idx_cluster_runs_ran_at ON cluster_runs(ran_at DESC);
CREATE INDEX IF NOT EXISTS idx_clusters_run_id ON clusters(run_id);
CREATE INDEX IF NOT EXISTS idx_clusters_fingerprint ON clusters(fingerprint);
CREATE INDEX IF NOT EXISTS idx_cluster_members_doc ON cluster_members(document_id);

-- Chat starters, references, study
CREATE INDEX IF NOT EXISTS idx_chat_starter_cache_created_at
    ON chat_starter_cache(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_passage_references_created_at
    ON passage_references(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_passage_references_document_id
    ON passage_references(document_id);
CREATE INDEX IF NOT EXISTS idx_passage_references_chunk_id
    ON passage_references(chunk_id);
CREATE INDEX study_cards_deck_due ON study_cards(deck_id, due_at);
CREATE INDEX study_reviews_card ON study_reviews(card_id);

-- Sparse terms and summaries
-- The query path walks in from the term side: a query activates a few dozen
-- terms and needs every chunk that shares one.
CREATE INDEX IF NOT EXISTS idx_chunk_sparse_terms_lookup
    ON chunk_sparse_terms(model_identity, term_id);
CREATE INDEX IF NOT EXISTS idx_document_summaries_document
    ON document_summaries(document_id, level);
CREATE INDEX IF NOT EXISTS idx_document_summaries_identity
    ON document_summaries(model_identity);
-- A document has at most one summary per (identity, level, section), so a
-- regeneration replaces rather than accumulates.
CREATE UNIQUE INDEX IF NOT EXISTS idx_document_summaries_unique
    ON document_summaries(document_id, model_identity, level, COALESCE(section, ''));

ANALYZE;

-- migration: 20260921000000_established_fact_kind
-- Widen conversation_memory_items.kind to admit 'established_fact': a fact the
-- conversation established from an explicit source (a cited page, a named
-- document, a URL), kept so later turns can rely on it without fetching the
-- source again.
--
-- SQLite cannot alter a CHECK constraint, so the table is rebuilt. The
-- referenced table is never renamed: with foreign-key enforcement on, RENAME
-- rewrites child REFERENCES clauses to the temporary name, which is exactly
-- the state this rebuild must not leave behind. The replacement is built
-- beside the original and swapped in. Two steps need care:
--
-- * FK checks are deferred to commit, so a superseded row never lands before
--   its replacement and the drop of the old parent is validated against the
--   new one.
-- * `PRAGMA defer_foreign_keys = ON` defers constraint errors but does NOT
--   suppress `ON DELETE CASCADE`: dropping `conversation_memory_items` cascades
--   into `conversation_memory_evidence`. We snapshot those evidence rows into a
--   temp table before the drop and restore them verbatim after the rename.
-- * Nor does it suppress `ON DELETE SET NULL`: the new table's
--   `superseded_by` names the old one until the rename, so the same drop
--   empties every supersession link. They are saved and restored too.
-- * The memory-invalidation triggers name the table in their bodies, and
--   RENAME re-parses every trigger — they are dropped first and recreated
--   verbatim afterwards so no statement ever runs with the name missing.
--
-- Ids are preserved verbatim, so evidence spans, supersession links and event
-- logs survive intact.
PRAGMA defer_foreign_keys = ON;

DROP TRIGGER trg_conversation_memory_invalidate_au;
DROP TRIGGER trg_conversation_memory_invalidate_ad;

CREATE TABLE conversation_memory_items_new (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN (
        'constraint', 'goal', 'decision', 'user_fact',
        'preference', 'open_question', 'established_fact',
        'unresolved_change')),
    state TEXT NOT NULL DEFAULT 'active'
        CHECK(state IN ('active', 'superseded', 'resolved')),
    -- Generated text for search and display. Renderers mark it as a label so
    -- it cannot be mistaken for something the user wrote.
    label TEXT NOT NULL,
    created_at_sequence INTEGER NOT NULL,
    changed_at_sequence INTEGER NOT NULL,
    superseded_by TEXT,
    revision INTEGER NOT NULL DEFAULT 0,
    review TEXT NOT NULL DEFAULT 'supported'
        CHECK(review IN ('supported', 'ambiguous')),
    -- JSON array of memory ids only, never memory text. Bounded and validated
    -- in Rust inside the same transaction that writes it.
    related_item_ids TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    -- A replacement that is deleted leaves the pointer null rather than taking
    -- the item it replaced with it. Written against the canonical name: once
    -- the swap below completes, this resolves to this very table.
    FOREIGN KEY (superseded_by) REFERENCES conversation_memory_items(id) ON DELETE SET NULL
);

INSERT INTO conversation_memory_items_new (
    id, conversation_id, kind, state, label,
    created_at_sequence, changed_at_sequence, superseded_by,
    revision, review, related_item_ids, created_at, updated_at)
SELECT
    id, conversation_id, kind, state, label,
    created_at_sequence, changed_at_sequence, superseded_by,
    revision, review, related_item_ids, created_at, updated_at
FROM conversation_memory_items;

CREATE TEMP TABLE _saved_conversation_memory_evidence AS
SELECT
    item_id, ordinal, message_id, sequence, role,
    start_byte, end_byte, content_digest, purpose
FROM conversation_memory_evidence;

CREATE TEMP TABLE _saved_conversation_memory_supersession AS
SELECT id, superseded_by
FROM conversation_memory_items
WHERE superseded_by IS NOT NULL;

DROP TABLE conversation_memory_items;

ALTER TABLE conversation_memory_items_new RENAME TO conversation_memory_items;

INSERT INTO conversation_memory_evidence (
    item_id, ordinal, message_id, sequence, role,
    start_byte, end_byte, content_digest, purpose
)
SELECT
    item_id, ordinal, message_id, sequence, role,
    start_byte, end_byte, content_digest, purpose
FROM _saved_conversation_memory_evidence;

DROP TABLE _saved_conversation_memory_evidence;

UPDATE conversation_memory_items
SET superseded_by = saved.superseded_by
FROM _saved_conversation_memory_supersession AS saved
WHERE conversation_memory_items.id = saved.id;

DROP TABLE _saved_conversation_memory_supersession;

CREATE INDEX IF NOT EXISTS idx_conversation_memory_items_active
    ON conversation_memory_items(conversation_id, state, kind);

-- Recreated verbatim from the init schema (lines 660-704 of
-- 20260916000000_init_schema.sql); keep them in step if those ever change.
CREATE TRIGGER IF NOT EXISTS trg_conversation_memory_invalidate_au
AFTER UPDATE OF content, role ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = NEW.conversation_id)
BEGIN
    DELETE FROM conversation_memory_items WHERE conversation_id = NEW.conversation_id;
    DELETE FROM conversation_memory_events WHERE conversation_id = NEW.conversation_id;
    DELETE FROM conversation_summaries WHERE conversation_id = NEW.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (NEW.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_rewritten', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_rewritten',
        updated_at = CURRENT_TIMESTAMP;
END;

CREATE TRIGGER IF NOT EXISTS trg_conversation_memory_invalidate_ad
AFTER DELETE ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = OLD.conversation_id)
BEGIN
    DELETE FROM conversation_memory_items WHERE conversation_id = OLD.conversation_id;
    DELETE FROM conversation_memory_events WHERE conversation_id = OLD.conversation_id;
    DELETE FROM conversation_summaries WHERE conversation_id = OLD.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (OLD.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_deleted', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_deleted',
        updated_at = CURRENT_TIMESTAMP;
END;

-- migration: 20260921020000_conversation_web_source_snapshots
-- Permanent per-conversation snapshots of cited web pages.
--
-- The global page cache (web-cache/) expires after 24 hours by design, and the
-- live page can change or vanish entirely. A citation in a conversation is a
-- record of what the user was *shown*, so the text of every page a
-- conversation actually read is archived beside the citation itself: months
-- later the conversation can still quote and discuss exactly what it cited,
-- whether or not the page still exists.
--
-- First snapshot wins: later fetches of the same URL do not overwrite the
-- archived text. A page that genuinely changed is new information, and new
-- information enters as a new cited source or an established_fact correction —
-- never by silently rewriting what an earlier answer was based on.
ALTER TABLE conversation_web_sources ADD COLUMN content TEXT;
ALTER TABLE conversation_web_sources ADD COLUMN content_fetched_at TEXT;
ALTER TABLE conversation_web_sources ADD COLUMN content_truncated INTEGER NOT NULL DEFAULT 0;

-- migration: 20260922000000_conversation_owned_documents
-- Files attached to a chat, rather than filed in the library.
--
-- Attaching a file used to be the same operation as adding one to the library:
-- a documents row, chunks, embeddings, FTS mirrors, a blob and a space
-- membership, permanent and vault-wide. A transcript dropped into the composer
-- to ask one question about it was indistinguishable, forever after, from a
-- document the user had deliberately filed.
--
-- An attachment is still extracted, chunked and embedded -- that is how the
-- turn reads and cites it -- but it now belongs to the conversation it arrived
-- in:
--
--   * hidden from the library listing and from the document count beside it
--   * excluded from vault-wide search and from every other chat's retrieval,
--     while its own chat can still search it on later turns
--   * deleted with that conversation
--
-- "Add to library" sets this column back to NULL and the row becomes an
-- ordinary document.
--
-- Deliberately no foreign key. Conversation-owned rows are removed through
-- DeleteDocumentUseCase, which also drops their vectors and releases their
-- library blob; a cascade would delete the row and orphan both. A dangling id
-- is collected at startup by that same use case.
ALTER TABLE documents ADD COLUMN owner_conversation_id TEXT;

CREATE INDEX IF NOT EXISTS idx_documents_owner_conversation
    ON documents(owner_conversation_id) WHERE owner_conversation_id IS NOT NULL;

-- migration: 20260923000000_shared_conversation_memory
-- Additive: preserve existing libraries and source-backed ledger identities.
CREATE TABLE conversation_memory_attributes (
    item_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    scope TEXT NOT NULL DEFAULT 'conversation' CHECK(scope IN ('conversation','space','personal')),
    space_id TEXT REFERENCES conversation_spaces(id) ON DELETE CASCADE,
    valid_from TEXT,
    valid_until TEXT,
    verified_at TEXT,
    forgotten INTEGER NOT NULL DEFAULT 0 CHECK(forgotten IN (0,1)),
    CHECK ((scope='space' AND space_id IS NOT NULL) OR (scope!='space' AND space_id IS NULL)),
    CHECK (valid_from IS NULL OR valid_until IS NULL OR valid_from < valid_until)
);
CREATE INDEX idx_memory_attributes_scope ON conversation_memory_attributes(scope, space_id, forgotten);
-- Sharing is deliberate; an extracted correction inherits its predecessor's
-- scope, but does not silently acquire a new validity interval or verification.
CREATE TRIGGER trg_memory_scope_superseded AFTER UPDATE OF superseded_by ON conversation_memory_items
WHEN NEW.superseded_by IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO conversation_memory_attributes(item_id,scope,space_id,forgotten)
    SELECT NEW.superseded_by,scope,space_id,forgotten FROM conversation_memory_attributes WHERE item_id=NEW.id;
END;

-- A rebuild may replace derived item IDs, but must not undo a user's decision
-- to stop saving the same source assertion. These contain no copied text.
CREATE TABLE conversation_memory_suppressions (
    message_id TEXT NOT NULL REFERENCES conversation_messages(id) ON DELETE CASCADE,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    content_digest TEXT NOT NULL,
    PRIMARY KEY(message_id,start_byte,end_byte,content_digest)
);
CREATE TRIGGER trg_memory_suppression_evidence AFTER INSERT ON conversation_memory_evidence
WHEN NEW.purpose='assertion' AND EXISTS (
    SELECT 1 FROM conversation_memory_suppressions s WHERE s.message_id=NEW.message_id
      AND s.content_digest=NEW.content_digest AND s.start_byte<NEW.end_byte AND s.end_byte>NEW.start_byte
)
BEGIN
    INSERT INTO conversation_memory_attributes(item_id,forgotten) VALUES (NEW.item_id,1)
    ON CONFLICT(item_id) DO UPDATE SET forgotten=1,scope='conversation',space_id=NULL;
    UPDATE conversation_memory_items SET state='resolved' WHERE id=NEW.item_id;
END;

-- migration: 20260923010000_narrow_memory_delete_invalidation
-- Deleting a message no longer wipes the whole memory ledger.
--
-- The old AFTER DELETE trigger cleared every item, event and summary of the
-- conversation on any message delete. Regenerate takes back the last turn by
-- deleting it, so every regenerate discarded memory the user had authored or
-- edited and forced a full rebuild.
--
-- Now:
-- * A delete that no extracted item cites leaves the ledger standing. The
--   watermark is clamped to the highest remaining sequence, and a summary that
--   covered the deleted message is dropped, since it may repeat its text.
-- * A delete that an extracted item cites still invalidates extraction: the
--   supersession chain those items took part in can no longer be trusted, so
--   the extracted ledger is cleared and rebuilt from the originals. Items the
--   user authored or edited survive it.
--
-- "Authored or edited by the user" is an item with a
-- `conversation_memory_attributes` row: only the user's remember, correct,
-- scope, dates, verify and forget actions (and the triggers that carry those
-- decisions forward) write one.
--
-- BEFORE DELETE because the evidence rows that say which items cite the
-- message are removed by the foreign-key cascade of the delete itself.
DROP TRIGGER trg_conversation_memory_invalidate_ad;

CREATE TRIGGER trg_conversation_memory_invalidate_bd
BEFORE DELETE ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = OLD.conversation_id)
 AND EXISTS (
    SELECT 1 FROM conversation_memory_evidence e
    WHERE e.message_id = OLD.id
      AND NOT EXISTS (
          SELECT 1 FROM conversation_memory_attributes a WHERE a.item_id = e.item_id)
 )
BEGIN
    DELETE FROM conversation_memory_items
    WHERE conversation_id = OLD.conversation_id
      AND NOT EXISTS (
          SELECT 1 FROM conversation_memory_attributes a
          WHERE a.item_id = conversation_memory_items.id);
    -- The user's own actions stay on record; they describe items that remain.
    DELETE FROM conversation_memory_events
    WHERE conversation_id = OLD.conversation_id AND operation NOT LIKE 'user\_%' ESCAPE '\';
    DELETE FROM conversation_summaries WHERE conversation_id = OLD.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (OLD.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_deleted', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_deleted',
        updated_at = CURRENT_TIMESTAMP;
END;

-- Runs after the invalidation above, which leaves nothing 'ready' to clamp.
CREATE TRIGGER trg_conversation_memory_clamp_ad
AFTER DELETE ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = OLD.conversation_id)
BEGIN
    DELETE FROM conversation_summaries
    WHERE conversation_id = OLD.conversation_id
      AND OLD.sequence > 0
      AND OLD.sequence <= COALESCE(
          (SELECT m.sequence FROM conversation_messages m
           WHERE m.id = conversation_summaries.up_to_message_id), 0);
    UPDATE conversation_memory_state
    SET processed_through_sequence = MIN(
            processed_through_sequence,
            COALESCE(
                (SELECT MAX(sequence) FROM conversation_messages
                 WHERE conversation_id = OLD.conversation_id),
                0)),
        updated_at = CURRENT_TIMESTAMP
    WHERE conversation_id = OLD.conversation_id
      AND validity = 'ready'
      AND processed_through_sequence > COALESCE(
          (SELECT MAX(sequence) FROM conversation_messages
           WHERE conversation_id = OLD.conversation_id),
          0);
END;

-- migration: 20260925000000_memory_attributes_space_index
-- Deleting a space cascades to its memory attributes by space_id. The only
-- index, idx_memory_attributes_scope, leads with scope, so that cascade (and
-- any lookup by space) scanned the whole table. Only space-scoped rows carry a
-- space_id, so the index is partial and stays small.
CREATE INDEX idx_memory_attributes_space
    ON conversation_memory_attributes(space_id)
    WHERE space_id IS NOT NULL;

-- migration: 20260927000000_vault_write_outbox
-- Only identities are queued. The worker reads the latest committed note.
-- Triggers make the note mutation and its writeback intent one transaction.
CREATE TABLE vault_write_outbox (
    note_id TEXT PRIMARY KEY NOT NULL,
    revision TEXT NOT NULL,
    mirror_complete INTEGER NOT NULL DEFAULT 0,
    retry_at INTEGER NOT NULL DEFAULT 0
);

CREATE TRIGGER vault_note_insert AFTER INSERT ON daily_notes_workspace BEGIN
    INSERT INTO vault_write_outbox(note_id, revision)
    VALUES (NEW.id, lower(hex(randomblob(16))))
    ON CONFLICT(note_id) DO UPDATE SET revision = excluded.revision, mirror_complete = 0, retry_at = 0;
END;

CREATE TRIGGER vault_note_update AFTER UPDATE OF title, content ON daily_notes_workspace BEGIN
    INSERT INTO vault_write_outbox(note_id, revision)
    VALUES (NEW.id, lower(hex(randomblob(16))))
    ON CONFLICT(note_id) DO UPDATE SET revision = excluded.revision, mirror_complete = 0, retry_at = 0;
END;

CREATE TRIGGER vault_note_delete AFTER DELETE ON daily_notes_workspace BEGIN
    INSERT INTO vault_write_outbox(note_id, revision)
    VALUES (OLD.id, lower(hex(randomblob(16))))
    ON CONFLICT(note_id) DO UPDATE SET revision = excluded.revision, mirror_complete = 0, retry_at = 0;
END;

-- migration: 20260927010000_summary_work_queue
CREATE TABLE summary_work_queue (
    document_id TEXT PRIMARY KEY NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    requested_at INTEGER NOT NULL,
    retry_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX summary_work_queue_order ON summary_work_queue(requested_at, document_id);

-- Admission is part of the same transaction that publishes the indexed
-- document state. The notification hook only wakes the worker; if it or its
-- connection fails, the durable intent still exists for startup recovery.
CREATE TRIGGER documents_enqueue_summary_work_after_insert
AFTER INSERT ON documents
WHEN NEW.status = 'indexed'
BEGIN
    INSERT INTO summary_work_queue(document_id, revision, requested_at)
    VALUES (NEW.id, lower(hex(randomblob(16))), unixepoch())
    ON CONFLICT(document_id) DO UPDATE SET
        revision = excluded.revision,
        requested_at = excluded.requested_at,
        retry_at = 0;
END;

CREATE TRIGGER documents_enqueue_summary_work_after_index
AFTER UPDATE OF status ON documents
WHEN NEW.status = 'indexed'
BEGIN
    INSERT INTO summary_work_queue(document_id, revision, requested_at)
    VALUES (NEW.id, lower(hex(randomblob(16))), unixepoch())
    ON CONFLICT(document_id) DO UPDATE SET
        revision = excluded.revision,
        requested_at = excluded.requested_at,
        retry_at = 0;
END;

-- migration: 20260927020000_vault_rescan_seen
-- Spill focus-rescan membership to SQLite so reconciliation stays bounded in
-- process memory even for very large vaults. run_id isolates concurrent scans.
CREATE TABLE IF NOT EXISTS vault_rescan_seen (
    run_id TEXT NOT NULL,
    note_id TEXT NOT NULL,
    PRIMARY KEY (run_id, note_id)
);

CREATE INDEX IF NOT EXISTS idx_vault_rescan_seen_run
    ON vault_rescan_seen(run_id);

-- migration: 20260927030000_summary_vector_cleanup
-- Keep vector identifiers until the derived summary index confirms removal.
-- This table deliberately has no document foreign key: a deletion tombstone
-- must outlive the document row it is cleaning up.
CREATE TABLE summary_vector_cleanup (
    vector_id TEXT NOT NULL,
    model_identity TEXT NOT NULL,
    requested_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (model_identity, vector_id)
);

CREATE INDEX summary_vector_cleanup_order
    ON summary_vector_cleanup(model_identity, requested_at, vector_id);

-- Capture every row deletion, including document FK cascades and callers that
-- bypass SummaryRepositoryPort::delete_for_document. The cleanup row commits
-- with the source-row deletion and survives the document's cascade.
CREATE TRIGGER document_summaries_capture_vector_delete
AFTER DELETE ON document_summaries
BEGIN
    INSERT OR IGNORE INTO summary_vector_cleanup(vector_id, model_identity)
    VALUES ('summary_' || OLD.id, OLD.model_identity);
END;

-- migration: 20260927040000_download_reconciliation_index
-- Supports the bounded terminal-session/model-file reconciliation scan.
CREATE INDEX IF NOT EXISTS idx_download_sessions_reconciliation
    ON download_sessions(model_id, model_file_name, created_at, id);

-- migration: 20260928000000_daily_note_sources
ALTER TABLE daily_notes_workspace
    ADD COLUMN sources_json TEXT NOT NULL DEFAULT '[]';

-- migration: 20260928010000_download_reconciliation_candidate_indexes
-- The event bridge revisits terminal sessions until their durable model-file
-- state agrees. Restrict candidate scans to terminal rows before joining each
-- model; without this partial index SQLite walks every session for a model.
CREATE INDEX IF NOT EXISTS idx_download_sessions_terminal_reconciliation
    ON download_sessions(model_id, state, model_file_name)
    WHERE state IN ('completed', 'failed', 'cancelled')
      AND model_id IS NOT NULL
      AND model_file_name IS NOT NULL;

-- Both completion branches check whether any file for the model is still
-- incomplete. Keep the status in the index so those correlated checks do not
-- fetch each model_files row just to reject it.
CREATE INDEX IF NOT EXISTS idx_model_files_model_status
    ON model_files(model_id, status);

-- migration: 20260930000000_custom_collections
CREATE TABLE IF NOT EXISTS custom_collections (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('manual', 'snapshot')),
    parent_id TEXT REFERENCES custom_collections(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_custom_collections_sibling_name
    ON custom_collections(COALESCE(parent_id, ''), name COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS custom_collection_documents (
    collection_id TEXT NOT NULL REFERENCES custom_collections(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    PRIMARY KEY (collection_id, document_id)
);

CREATE INDEX IF NOT EXISTS idx_custom_collection_documents_document_id
    ON custom_collection_documents(document_id);

-- migration: 20260930010000_custom_collections_import_receipt
CREATE TABLE IF NOT EXISTS custom_collection_import_receipts (
    payload_sha256 TEXT PRIMARY KEY NOT NULL,
    imported_at TEXT NOT NULL
);

-- migration: 20260930020000_learning_studio
CREATE TABLE learning_programs (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, goal TEXT NOT NULL, status TEXT NOT NULL CHECK(status IN ('draft','active')),
  revision INTEGER NOT NULL, prior_knowledge TEXT NOT NULL, minutes_per_session INTEGER NOT NULL,
  model_name TEXT NOT NULL, current_lesson_id TEXT, created_at INTEGER NOT NULL
);
CREATE TABLE learning_modules (
  id TEXT PRIMARY KEY, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL, title TEXT NOT NULL, summary TEXT NOT NULL, outcomes_json TEXT NOT NULL,
  UNIQUE(program_id, ordinal), UNIQUE(program_id, id)
);
CREATE TABLE learning_lessons (
  id TEXT PRIMARY KEY, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  module_id TEXT NOT NULL REFERENCES learning_modules(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL,
  title TEXT NOT NULL, objective TEXT NOT NULL, estimated_minutes INTEGER NOT NULL,
  preparation TEXT NOT NULL CHECK(preparation IN ('outline','ready')), completed INTEGER NOT NULL DEFAULT 0,
  UNIQUE(module_id, ordinal), UNIQUE(program_id, id)
);
CREATE TABLE learning_sources (
  id TEXT NOT NULL, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  title TEXT NOT NULL, url TEXT, excerpt TEXT NOT NULL, acquired_at INTEGER NOT NULL,
  PRIMARY KEY(program_id, id)
);
CREATE TABLE learning_blocks (
  lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL,
  kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL, source_ids_json TEXT NOT NULL,
  PRIMARY KEY(lesson_id, ordinal)
);
CREATE TABLE learning_questions (
  id TEXT PRIMARY KEY, lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE,
  module_id TEXT NOT NULL REFERENCES learning_modules(id) ON DELETE CASCADE, kind TEXT NOT NULL,
  prompt TEXT NOT NULL, options_json TEXT NOT NULL, source_ids_json TEXT NOT NULL, ordinal INTEGER NOT NULL,
  UNIQUE(lesson_id, kind, ordinal)
);
CREATE TABLE learning_answer_keys (
  question_id TEXT PRIMARY KEY REFERENCES learning_questions(id) ON DELETE CASCADE,
  correct_index INTEGER NOT NULL, explanation TEXT NOT NULL
);
CREATE TABLE learning_attempts (
  id TEXT PRIMARY KEY, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  module_id TEXT NOT NULL, lesson_id TEXT, kind TEXT NOT NULL, correct INTEGER NOT NULL, total INTEGER NOT NULL,
  answers_json TEXT NOT NULL, results_json TEXT NOT NULL, submitted_at INTEGER NOT NULL, payload_hash TEXT NOT NULL,
  FOREIGN KEY(program_id, module_id) REFERENCES learning_modules(program_id, id) ON DELETE CASCADE,
  FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);
CREATE INDEX learning_attempts_program ON learning_attempts(program_id, submitted_at);

-- migration: 20260930030000_learning_memory
-- Learning Studio links to canonical journal pages and Study decks. The
-- program owns only these links and draft/origin records; deleting a program
-- leaves journals, notes, decks, cards, and review history intact.
CREATE TABLE learning_memory (
    program_id TEXT PRIMARY KEY REFERENCES learning_programs(id) ON DELETE CASCADE,
    journal_id TEXT UNIQUE REFERENCES journals(id) ON DELETE SET NULL,
    deck_id TEXT UNIQUE REFERENCES study_decks(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_lesson_note_links (
    program_id TEXT NOT NULL REFERENCES learning_memory(program_id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    note_id TEXT NOT NULL UNIQUE REFERENCES daily_notes_workspace(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, lesson_id),
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);

CREATE TABLE learning_card_drafts (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_memory(program_id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    question TEXT NOT NULL,
    answer TEXT NOT NULL,
    explanation TEXT NOT NULL,
    source_ids_json TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('generated', 'manual')),
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'accepted', 'discarded')),
    accepted_card_id TEXT REFERENCES study_cards(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);
CREATE INDEX learning_card_drafts_program_status
    ON learning_card_drafts(program_id, status, created_at);

CREATE TABLE learning_card_origins (
    card_id TEXT PRIMARY KEY REFERENCES study_cards(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_memory(program_id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('generated', 'manual')),
    source_ids_json TEXT NOT NULL,
    accepted_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);

ALTER TABLE study_cards ADD COLUMN format TEXT NOT NULL DEFAULT 'multiple_choice'
    CHECK(format IN ('multiple_choice', 'question_answer'));
ALTER TABLE study_cards ADD COLUMN scheduler_version TEXT NOT NULL DEFAULT 'expanding_v1'
    CHECK(scheduler_version IN ('expanding_v1'));
ALTER TABLE study_reviews ADD COLUMN scheduler_version TEXT NOT NULL DEFAULT 'expanding_v1'
    CHECK(scheduler_version IN ('expanding_v1'));

-- migration: 20260930040000_learning_canvas
-- Canvas scene state and named snapshots belong to a Learning Studio program.
-- Mutations carry client-stable operation IDs so retries are transactionally safe.
CREATE TABLE learning_canvases (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    scene_json TEXT NOT NULL,
    element_count INTEGER NOT NULL CHECK(element_count >= 0),
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(program_id, id),
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);
CREATE INDEX learning_canvases_program ON learning_canvases(program_id, updated_at DESC);

CREATE TABLE learning_canvas_snapshots (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    canvas_id TEXT NOT NULL,
    name TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    scene_json TEXT NOT NULL,
    element_count INTEGER NOT NULL CHECK(element_count >= 0),
    canvas_revision INTEGER NOT NULL CHECK(canvas_revision >= 0),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, canvas_id)
        REFERENCES learning_canvases(program_id, id) ON DELETE CASCADE
);
CREATE INDEX learning_canvas_snapshots_canvas
    ON learning_canvas_snapshots(program_id, canvas_id, created_at, id);

CREATE TABLE learning_canvas_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    canvas_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('create', 'save', 'snapshot', 'restore')),
    payload_hash TEXT NOT NULL,
    result_revision INTEGER NOT NULL CHECK(result_revision >= 0),
    result_snapshot_id TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, canvas_id)
        REFERENCES learning_canvases(program_id, id) ON DELETE CASCADE
);
CREATE INDEX learning_canvas_operations_canvas
    ON learning_canvas_operations(program_id, canvas_id, created_at);

-- migration: 20260930050000_learning_source_library
-- Logical program-scoped sources own immutable, addressable captured versions.
CREATE TABLE learning_source_library (
    id TEXT NOT NULL,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('web','document','pasted')),
    origin TEXT NOT NULL,
    requested_url TEXT,
    freshness_policy TEXT NOT NULL CHECK(freshness_policy IN ('fixed','manual','before_use')),
    active_version_id TEXT,
    pending_version_id TEXT,
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(program_id,id)
);

CREATE TABLE learning_source_versions (
    id TEXT NOT NULL,
    program_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    version_number INTEGER NOT NULL CHECK(version_number >= 1),
    title TEXT NOT NULL,
    publisher TEXT,
    requested_url TEXT,
    resolved_url TEXT,
    full_text TEXT NOT NULL,
    excerpt TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    word_count INTEGER NOT NULL CHECK(word_count >= 0),
    truncated INTEGER NOT NULL CHECK(truncated IN (0,1)),
    extraction_version TEXT NOT NULL,
    acquired_at INTEGER NOT NULL,
    PRIMARY KEY(program_id,id),
    UNIQUE(program_id,source_id,version_number),
    UNIQUE(program_id,source_id,content_sha256),
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_source_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('add_web','add_document','add_text','refresh','adopt','policy')),
    payload_hash TEXT NOT NULL,
    result_version_id TEXT,
    result_revision INTEGER NOT NULL CHECK(result_revision >= 0),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_source_refresh_checks (
    operation_id TEXT PRIMARY KEY REFERENCES learning_source_operations(operation_id) ON DELETE CASCADE,
    program_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('unchanged','update_available','failed')),
    checked_at INTEGER NOT NULL,
    active_digest TEXT,
    pending_version_id TEXT,
    message TEXT,
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE
);
CREATE INDEX learning_source_checks_history
    ON learning_source_refresh_checks(program_id,source_id,checked_at DESC);

-- Preserve all source IDs already embedded in prepared lessons/questions. Legacy
-- excerpts were bounded at acquisition, so mark their extraction accordingly.
INSERT INTO learning_source_library(
    id,program_id,kind,origin,requested_url,freshness_policy,active_version_id,
    pending_version_id,revision,created_at,updated_at
)
SELECT id,program_id,
       CASE WHEN url IS NOT NULL THEN 'web' ELSE 'document' END,
       CASE WHEN url IS NOT NULL THEN url
            WHEN instr(id, ':') > 0 THEN substr(id, 1, instr(id, ':') - 1)
            ELSE id END,
       url,
       CASE WHEN url IS NOT NULL THEN 'manual' ELSE 'fixed' END,
       id,NULL,0,acquired_at,acquired_at
FROM learning_sources;

INSERT INTO learning_source_versions(
    id,program_id,source_id,version_number,title,publisher,requested_url,resolved_url,
    full_text,excerpt,content_sha256,word_count,truncated,extraction_version,acquired_at
)
SELECT id,program_id,id,1,title,NULL,url,url,excerpt,excerpt,'',0,1,
       'legacy_bounded_extraction_v1',acquired_at
FROM learning_sources;

-- migration: 20260930060000_learning_practice_workbench
CREATE TABLE learning_practice_sessions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    lesson_title TEXT NOT NULL,
    lesson_objective TEXT NOT NULL,
    task_prompt TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('active','submitted')),
    mode TEXT NOT NULL CHECK(mode IN ('explore','practice','demonstrate')),
    revision INTEGER NOT NULL DEFAULT 0,
    source_version_ids_json TEXT NOT NULL,
    rubric_json TEXT NOT NULL,
    revealed_solution TEXT,
    revealed_solution_citations_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    submitted_at INTEGER,
    FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id,id) ON DELETE CASCADE,
    UNIQUE(program_id,id)
);
CREATE INDEX learning_practice_sessions_program ON learning_practice_sessions(program_id,created_at DESC);

CREATE TABLE learning_practice_artifact_revisions (
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    text TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(session_id,revision),
    UNIQUE(operation_id),
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_practice_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('start','save_artifact','change_mode','open_source','tutor','reveal_solution','submit','accept_proposal','reject_proposal')),
    payload_hash TEXT NOT NULL,
    response_id TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);
CREATE INDEX learning_practice_operations_session ON learning_practice_operations(program_id,session_id,created_at);

CREATE TABLE learning_practice_assistance (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    operation_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK(kind IN ('source_opened','tutor_response','hint','solution_revealed','mode_changed')),
    mode TEXT NOT NULL CHECK(mode IN ('explore','practice','demonstrate')),
    artifact_revision INTEGER NOT NULL,
    details_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);
CREATE INDEX learning_practice_assistance_session ON learning_practice_assistance(session_id,created_at,id);

CREATE TABLE learning_practice_tutor_turns (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    operation_id TEXT NOT NULL UNIQUE,
    prompt TEXT NOT NULL,
    response TEXT NOT NULL,
    request_kind TEXT NOT NULL CHECK(request_kind IN ('hint','question','critique')),
    hint_level TEXT,
    citations_json TEXT NOT NULL,
    proposal_ids_json TEXT NOT NULL,
    model_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);
CREATE INDEX learning_practice_turns_session ON learning_practice_tutor_turns(session_id,created_at,id);

CREATE TABLE learning_practice_proposals (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    tutor_turn_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN ('misconception','follow_up')),
    text TEXT NOT NULL,
    evidence_quote TEXT,
    status TEXT NOT NULL CHECK(status IN ('pending','accepted','rejected')),
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(tutor_turn_id) REFERENCES learning_practice_tutor_turns(id) ON DELETE SET NULL
);
CREATE INDEX learning_practice_proposals_session ON learning_practice_proposals(session_id,created_at,id);

CREATE TABLE learning_practice_submissions (
    session_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    grade_status TEXT NOT NULL CHECK(grade_status IN ('provisional','uncertain')),
    artifact_revision INTEGER NOT NULL,
    artifact_text TEXT NOT NULL,
    rubric_json TEXT NOT NULL,
    criteria_json TEXT NOT NULL,
    evidence_json TEXT NOT NULL,
    assistance_json TEXT NOT NULL,
    mode TEXT NOT NULL CHECK(mode IN ('explore','practice','demonstrate')),
    grader_model TEXT NOT NULL,
    submitted_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_practice_evidence_events (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    dimension TEXT NOT NULL CHECK(dimension IN ('recall','explanation','application','transfer')),
    observed INTEGER NOT NULL CHECK(observed IN (0,1)),
    observation TEXT NOT NULL,
    evidence_quote TEXT,
    assistance_kinds_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id) REFERENCES learning_practice_sessions(program_id,id) ON DELETE CASCADE
);
CREATE INDEX learning_practice_evidence_session ON learning_practice_evidence_events(session_id,dimension);

-- migration: 20260930070000_learning_assessment_evidence
-- Versioned, renderer-safe assessments and a shared evidence timeline.
-- Answer keys are deliberately separated from public item records so normal
-- workspace reads cannot leak them before a form is submitted.
CREATE TABLE learning_outcome_definitions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    module_id TEXT,
    lesson_id TEXT,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    created_at INTEGER NOT NULL,
    UNIQUE(program_id,id),
    UNIQUE(program_id,module_id,ordinal),
    FOREIGN KEY(program_id,module_id)
        REFERENCES learning_modules(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(program_id,lesson_id)
        REFERENCES learning_lessons(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_assessment_blueprints (
    id TEXT NOT NULL,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    predecessor_revision INTEGER,
    purpose TEXT NOT NULL CHECK(purpose IN (
        'practice','checkpoint','module_test','cumulative','transfer'
    )),
    title TEXT NOT NULL,
    instructions TEXT NOT NULL,
    expected_minutes INTEGER NOT NULL CHECK(expected_minutes BETWEEN 1 AND 480),
    allowed_aids_json TEXT NOT NULL,
    passing_score REAL NOT NULL CHECK(passing_score >= 0 AND passing_score <= 1),
    rubric_json TEXT NOT NULL,
    feedback_timing TEXT NOT NULL CHECK(feedback_timing IN ('immediate','after_batch','after_submission')),
    source_version_ids_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('draft','accepted','retired')),
    change_reason TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(id,revision),
    UNIQUE(program_id,id,revision),
    CHECK(
        (predecessor_revision IS NULL AND revision=1)
        OR predecessor_revision=revision-1
    )
);
CREATE INDEX learning_assessment_blueprints_program
    ON learning_assessment_blueprints(program_id,status,created_at DESC,id,revision);

CREATE TABLE learning_assessment_blueprint_slots (
    blueprint_id TEXT NOT NULL,
    blueprint_revision INTEGER NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE RESTRICT,
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','short_answer','explanation','ordering','artifact'
    )),
    difficulty INTEGER NOT NULL CHECK(difficulty BETWEEN 1 AND 5),
    difficulty_max INTEGER NOT NULL CHECK(difficulty_max BETWEEN difficulty AND 5),
    points REAL NOT NULL CHECK(points > 0),
    PRIMARY KEY(blueprint_id,blueprint_revision,ordinal),
    FOREIGN KEY(blueprint_id,blueprint_revision)
        REFERENCES learning_assessment_blueprints(id,revision) ON DELETE CASCADE
);

CREATE TABLE learning_assessment_candidates (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE RESTRICT,
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','short_answer','explanation','ordering','artifact'
    )),
    difficulty INTEGER NOT NULL CHECK(difficulty BETWEEN 1 AND 5),
    prompt TEXT NOT NULL,
    options_json TEXT NOT NULL,
    artifact_kind TEXT,
    rubric_json TEXT NOT NULL,
    source_version_ids_json TEXT NOT NULL,
    authored_by TEXT NOT NULL CHECK(authored_by IN ('person','model','import')),
    author_model TEXT,
    content_sha256 TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(program_id,content_sha256),
    UNIQUE(program_id,id)
);
CREATE TABLE learning_assessment_candidate_outcomes (
    candidate_id TEXT NOT NULL REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE RESTRICT,
    PRIMARY KEY(candidate_id,outcome_id)
);

CREATE TABLE learning_assessment_answer_keys (
    candidate_id TEXT PRIMARY KEY REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    selected_index INTEGER,
    accepted_answers_json TEXT NOT NULL,
    ordered_values_json TEXT NOT NULL,
    explanation TEXT NOT NULL,
    CHECK(selected_index IS NULL OR selected_index >= 0)
);

-- Candidate authoring is scoped to an immutable blueprint revision. A later
-- blueprint may request the same outcomes, but it cannot select another
-- revision's prompts or frozen source set from the program-wide bank.
CREATE TABLE learning_assessment_blueprint_candidates (
    program_id TEXT NOT NULL,
    blueprint_id TEXT NOT NULL,
    blueprint_revision INTEGER NOT NULL,
    candidate_id TEXT NOT NULL,
    PRIMARY KEY(blueprint_id,blueprint_revision,candidate_id),
    FOREIGN KEY(program_id,blueprint_id,blueprint_revision)
        REFERENCES learning_assessment_blueprints(program_id,id,revision) ON DELETE CASCADE,
    FOREIGN KEY(program_id,candidate_id)
        REFERENCES learning_assessment_candidates(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_assessment_forms (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    blueprint_id TEXT NOT NULL,
    blueprint_revision INTEGER NOT NULL,
    retake_of_form_id TEXT REFERENCES learning_assessment_forms(id) ON DELETE SET NULL,
    status TEXT NOT NULL CHECK(status IN ('active','submitted','interrupted')),
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    title TEXT NOT NULL,
    instructions TEXT NOT NULL,
    expected_minutes INTEGER NOT NULL CHECK(expected_minutes BETWEEN 1 AND 480),
    allowed_aids_json TEXT NOT NULL,
    purpose TEXT NOT NULL CHECK(purpose IN (
        'practice','checkpoint','module_test','cumulative','transfer'
    )),
    passing_score REAL NOT NULL CHECK(passing_score >= 0 AND passing_score <= 1),
    rubric_json TEXT NOT NULL,
    feedback_timing TEXT NOT NULL CHECK(feedback_timing IN ('immediate','after_batch','after_submission')),
    source_version_ids_json TEXT NOT NULL,
    model_name TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    submitted_at INTEGER,
    FOREIGN KEY(blueprint_id,blueprint_revision)
        REFERENCES learning_assessment_blueprints(id,revision) ON DELETE RESTRICT,
    CHECK(
        (status='submitted' AND submitted_at IS NOT NULL)
        OR (status!='submitted' AND submitted_at IS NULL)
    )
);
CREATE INDEX learning_assessment_forms_program
    ON learning_assessment_forms(program_id,created_at DESC,id);

CREATE TABLE learning_assessment_form_items (
    form_id TEXT NOT NULL REFERENCES learning_assessment_forms(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    candidate_id TEXT NOT NULL REFERENCES learning_assessment_candidates(id) ON DELETE RESTRICT,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE RESTRICT,
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','short_answer','explanation','ordering','artifact'
    )),
    difficulty INTEGER NOT NULL CHECK(difficulty BETWEEN 1 AND 5),
    prompt TEXT NOT NULL,
    options_json TEXT NOT NULL,
    artifact_kind TEXT,
    rubric_json TEXT NOT NULL,
    points REAL NOT NULL CHECK(points > 0),
    previously_exposed INTEGER NOT NULL CHECK(previously_exposed IN (0,1)),
    PRIMARY KEY(form_id,ordinal),
    UNIQUE(form_id,candidate_id)
);
CREATE TABLE learning_assessment_form_item_outcomes (
    form_id TEXT NOT NULL,
    item_ordinal INTEGER NOT NULL,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE RESTRICT,
    PRIMARY KEY(form_id,item_ordinal,outcome_id),
    FOREIGN KEY(form_id,item_ordinal)
        REFERENCES learning_assessment_form_items(form_id,ordinal) ON DELETE CASCADE
);

CREATE TABLE learning_assessment_response_revisions (
    form_id TEXT NOT NULL REFERENCES learning_assessment_forms(id) ON DELETE CASCADE,
    item_ordinal INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    selected_index INTEGER,
    text_response TEXT,
    ordered_values_json TEXT NOT NULL,
    artifact_json TEXT,
    assistance_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    PRIMARY KEY(form_id,item_ordinal,revision),
    FOREIGN KEY(form_id,item_ordinal)
        REFERENCES learning_assessment_form_items(form_id,ordinal) ON DELETE CASCADE,
    CHECK(selected_index IS NULL OR selected_index >= 0)
);

CREATE TABLE learning_assessment_submissions (
    form_id TEXT PRIMARY KEY REFERENCES learning_assessment_forms(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    score REAL NOT NULL CHECK(score >= 0 AND score <= 1),
    passed INTEGER NOT NULL CHECK(passed IN (0,1)),
    grade_status TEXT NOT NULL CHECK(grade_status IN (
        'deterministic','provisional','uncertain','needs_review'
    )),
    grader_model TEXT,
    grader_disagreement_json TEXT NOT NULL,
    feedback TEXT NOT NULL,
    submitted_at INTEGER NOT NULL
);

CREATE TABLE learning_assessment_item_results (
    form_id TEXT NOT NULL REFERENCES learning_assessment_submissions(form_id) ON DELETE CASCADE,
    item_ordinal INTEGER NOT NULL,
    score REAL NOT NULL CHECK(score >= 0 AND score <= 1),
    correct INTEGER CHECK(correct IN (0,1)),
    grade_status TEXT NOT NULL CHECK(grade_status IN (
        'deterministic','provisional','uncertain','needs_review'
    )),
    feedback TEXT NOT NULL,
    criterion_results_json TEXT NOT NULL,
    artifact_quotes_json TEXT NOT NULL,
    PRIMARY KEY(form_id,item_ordinal),
    FOREIGN KEY(form_id,item_ordinal)
        REFERENCES learning_assessment_form_items(form_id,ordinal) ON DELETE RESTRICT
);

CREATE TABLE learning_evidence_events (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outcome_id TEXT REFERENCES learning_outcome_definitions(id) ON DELETE SET NULL,
    source_kind TEXT NOT NULL CHECK(source_kind IN (
        'practice','assessment','recall','practical','simulation','manual'
    )),
    source_id TEXT NOT NULL,
    dimension TEXT NOT NULL CHECK(dimension IN (
        'recall','explanation','application','transfer'
    )),
    result TEXT NOT NULL CHECK(result IN (
        'observed','not_observed','uncertain','not_assessed'
    )),
    score REAL CHECK(score >= 0 AND score <= 1),
    observation TEXT NOT NULL,
    evidence_quote TEXT,
    assistance_json TEXT NOT NULL,
    observed_at INTEGER NOT NULL
);
CREATE INDEX learning_evidence_timeline
    ON learning_evidence_events(program_id,outcome_id,observed_at DESC,id);

CREATE TABLE learning_follow_up_recommendations (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outcome_id TEXT REFERENCES learning_outcome_definitions(id) ON DELETE SET NULL,
    reason_code TEXT NOT NULL CHECK(reason_code IN (
        'missed_outcome','assisted_success','low_transfer','stale_evidence','uncertain_grade'
    )),
    explanation TEXT NOT NULL,
    action_kind TEXT NOT NULL CHECK(action_kind IN (
        'lesson','practice','assessment','recall','practical'
    )),
    action_ref TEXT,
    status TEXT NOT NULL CHECK(status IN ('pending','accepted','dismissed','completed')),
    evidence_event_ids_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    decided_at INTEGER
);
CREATE INDEX learning_follow_up_program
    ON learning_follow_up_recommendations(program_id,status,created_at DESC,id);

CREATE TABLE learning_assessment_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    form_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN (
        'create_blueprint','create_form','save_response','interrupt','submit','decide_follow_up'
    )),
    payload_hash TEXT NOT NULL,
    response_id TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(form_id) REFERENCES learning_assessment_forms(id) ON DELETE CASCADE
);

-- migration: 20260930080000_learning_curriculum_jobs
-- Accepted curriculum is a chain of immutable snapshots. The current program
-- tables remain the materialized read model; publishing a revision replaces
-- that read model transactionally only after the snapshot is complete.
CREATE TABLE learning_curriculum_revisions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    predecessor_id TEXT REFERENCES learning_curriculum_revisions(id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK(status IN ('draft','accepted','superseded')),
    reason TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    snapshot_sha256 TEXT NOT NULL,
    required_lesson_count INTEGER NOT NULL CHECK(required_lesson_count >= 0),
    resume_lesson_id TEXT,
    created_at INTEGER NOT NULL,
    accepted_at INTEGER,
    UNIQUE(program_id,revision),
    UNIQUE(program_id,snapshot_sha256),
    CHECK(
        (status='draft' AND accepted_at IS NULL)
        OR (status IN ('accepted','superseded') AND accepted_at IS NOT NULL)
    )
);
CREATE UNIQUE INDEX learning_curriculum_one_draft
    ON learning_curriculum_revisions(program_id) WHERE status='draft';
CREATE UNIQUE INDEX learning_curriculum_one_accepted
    ON learning_curriculum_revisions(program_id) WHERE status='accepted';

CREATE TABLE learning_curriculum_changes (
    revision_id TEXT NOT NULL REFERENCES learning_curriculum_revisions(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    operation TEXT NOT NULL CHECK(operation IN (
        'add','edit','move','skip','replace','challenge','restore'
    )),
    lesson_id TEXT,
    before_json TEXT,
    after_json TEXT,
    explanation TEXT NOT NULL,
    PRIMARY KEY(revision_id,ordinal)
);

CREATE TABLE learning_curriculum_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN (
        'create_revision','accept_revision','discard_revision','cancel_job','retry_job','save_diagnostic','publish_job','start_job'
    )),
    payload_hash TEXT NOT NULL,
    result_id TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_generation_jobs (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN (
        'program','diagnostic','curriculum_revision','lesson_preparation','assessment','practical'
    )),
    status TEXT NOT NULL CHECK(status IN (
        'pending','running','completed','failed','cancelled','interrupted'
    )),
    requested_json TEXT NOT NULL,
    base_revision_number INTEGER NOT NULL DEFAULT 0 CHECK(base_revision_number >= 0),
    progress_current INTEGER NOT NULL DEFAULT 0 CHECK(progress_current >= 0),
    progress_total INTEGER NOT NULL CHECK(progress_total >= 1),
    progress_message TEXT NOT NULL,
    staged_result_json TEXT,
    published_result_id TEXT,
    error_code TEXT,
    error_message TEXT,
    retry_of_job_id TEXT REFERENCES learning_generation_jobs(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER,
    heartbeat_at INTEGER,
    CHECK(progress_current <= progress_total),
    CHECK(
        (status IN ('pending','running') AND finished_at IS NULL)
        OR (status NOT IN ('pending','running') AND finished_at IS NOT NULL)
    ),
    CHECK(status!='completed' OR published_result_id IS NOT NULL)
);
CREATE INDEX learning_generation_jobs_program
    ON learning_generation_jobs(program_id,created_at DESC,id);

CREATE TABLE learning_generation_job_events (
    job_id TEXT NOT NULL REFERENCES learning_generation_jobs(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    status TEXT NOT NULL CHECK(status IN (
        'pending','running','completed','failed','cancelled','interrupted'
    )),
    progress_current INTEGER NOT NULL CHECK(progress_current >= 0),
    message TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(job_id,ordinal)
);

CREATE TABLE learning_diagnostic_attempts (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL CHECK(status IN ('active','submitted','skipped')),
    prompt_json TEXT NOT NULL,
    response_json TEXT NOT NULL,
    findings_json TEXT NOT NULL,
    source_coverage_gaps_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    submitted_at INTEGER,
    CHECK(
        (status='active' AND submitted_at IS NULL)
        OR (status!='active' AND submitted_at IS NOT NULL)
    )
);

CREATE TABLE learning_diagnostic_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    diagnostic_id TEXT NOT NULL REFERENCES learning_diagnostic_attempts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('start','submit','skip')),
    payload_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

ALTER TABLE learning_lessons ADD COLUMN curriculum_state TEXT NOT NULL DEFAULT 'outline'
    CHECK(curriculum_state IN ('outline','ready','completed','skipped','replaced','challenged'));
ALTER TABLE learning_lessons ADD COLUMN replacement_lesson_id TEXT;

-- migration: 20260930090000_learning_practical_work
-- Generic practical activities plus the engineering runtime/simulation pack.
-- Activity specifications are immutable after the first run; revisions create a
-- new activity row so historical attempts always reopen against their exact brief.
CREATE TABLE learning_runtime_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    engine TEXT NOT NULL CHECK(engine IN ('docker','podman')),
    image_id TEXT NOT NULL CHECK(
        image_id GLOB 'sha256:*'
        AND length(image_id)=71
        AND substr(image_id,8) NOT GLOB '*[^0-9a-f]*'
    ),
    command_json TEXT NOT NULL,
    limits_json TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE learning_runtime_profile_operations (
    operation_id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL REFERENCES learning_runtime_profiles(id) ON DELETE CASCADE,
    payload_hash TEXT NOT NULL,
    result_revision INTEGER NOT NULL CHECK(result_revision >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_practical_activities (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    predecessor_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN (
        'code_lab','debugging','code_review','incident','system_design',
        'project','interview','conversation','writing_revision','custom'
    )),
    title TEXT NOT NULL,
    brief TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('draft','ready','retired')),
    practice_mode TEXT NOT NULL CHECK(practice_mode IN ('explore','practice','demonstrate')),
    allowed_aids_json TEXT NOT NULL,
    outcome_ids_json TEXT NOT NULL,
    source_version_ids_json TEXT NOT NULL,
    rubric_json TEXT NOT NULL,
    runtime_kind TEXT NOT NULL CHECK(runtime_kind IN ('none','container')),
    runtime_profile_id TEXT REFERENCES learning_runtime_profiles(id) ON DELETE RESTRICT,
    runtime_engine TEXT CHECK(runtime_engine IN ('docker','podman')),
    runtime_image_id TEXT,
    runtime_command_json TEXT,
    runtime_limits_json TEXT,
    generator_model TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(program_id,id),
    FOREIGN KEY(program_id,lesson_id)
        REFERENCES learning_lessons(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(program_id,predecessor_id)
        REFERENCES learning_practical_activities(program_id,id) ON DELETE SET NULL,
    CHECK(
        (runtime_kind='none' AND runtime_profile_id IS NULL AND runtime_engine IS NULL AND runtime_image_id IS NULL AND runtime_command_json IS NULL AND runtime_limits_json IS NULL)
        OR
        (runtime_kind='container' AND runtime_profile_id IS NOT NULL AND runtime_engine IS NOT NULL AND runtime_image_id IS NOT NULL AND runtime_command_json IS NOT NULL AND runtime_limits_json IS NOT NULL)
    )
);
CREATE INDEX learning_practical_activities_program
    ON learning_practical_activities(program_id,lesson_id,created_at,id);

CREATE TABLE learning_practical_activity_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    activity_id TEXT NOT NULL REFERENCES learning_practical_activities(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('generate','revise','retire')),
    payload_hash TEXT NOT NULL,
    result_revision INTEGER NOT NULL CHECK(result_revision >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_practical_files (
    activity_id TEXT NOT NULL REFERENCES learning_practical_activities(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    path TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('starter','check','reference','solution')),
    content TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    editable INTEGER NOT NULL CHECK(editable IN (0,1)),
    PRIMARY KEY(activity_id,path),
    UNIQUE(activity_id,ordinal),
    CHECK(role='starter' OR editable=0)
);

-- A run owns the exact learner file snapshot and runtime image ID it used.
-- Hidden check and solution files remain backend-only and never enter renderer DTOs.
CREATE TABLE learning_practical_runs (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    activity_id TEXT NOT NULL,
    activity_revision INTEGER NOT NULL CHECK(activity_revision >= 0),
    activity_snapshot_json TEXT NOT NULL,
    practice_session_id TEXT,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    engine TEXT CHECK(engine IN ('docker','podman')),
    image_id TEXT,
    status TEXT NOT NULL CHECK(status IN (
        'pending','running','passed','failed','timed_out','cancelled','interrupted','runtime_unavailable'
    )),
    learner_files_json TEXT NOT NULL,
    stdout TEXT NOT NULL DEFAULT '',
    stderr TEXT NOT NULL DEFAULT '',
    output_truncated INTEGER NOT NULL DEFAULT 0 CHECK(output_truncated IN (0,1)),
    exit_code INTEGER,
    duration_ms INTEGER,
    check_results_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    completed_at INTEGER,
    UNIQUE(program_id,id),
    FOREIGN KEY(program_id,activity_id)
        REFERENCES learning_practical_activities(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(program_id,practice_session_id)
        REFERENCES learning_practice_sessions(program_id,id) ON DELETE SET NULL,
    CHECK(
        (status IN ('pending','running') AND completed_at IS NULL)
        OR
        (status NOT IN ('pending','running') AND completed_at IS NOT NULL)
    )
);
CREATE INDEX learning_practical_runs_activity
    ON learning_practical_runs(program_id,activity_id,created_at DESC,id);

CREATE TABLE learning_practical_run_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    run_id TEXT NOT NULL REFERENCES learning_practical_runs(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('start','cancel')),
    payload_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,run_id)
        REFERENCES learning_practical_runs(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_practical_run_checks (
    run_id TEXT NOT NULL REFERENCES learning_practical_runs(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    name TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('passed','failed','error','not_run')),
    message TEXT NOT NULL,
    duration_ms INTEGER,
    PRIMARY KEY(run_id,ordinal)
);

-- Simulations reuse the practical activity brief/rubric but keep every role turn.
-- A model turn is feedback or scenario state, never evidence by itself.
CREATE TABLE learning_simulation_sessions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    activity_id TEXT NOT NULL,
    activity_revision INTEGER NOT NULL CHECK(activity_revision >= 0),
    activity_snapshot_json TEXT NOT NULL,
    practice_session_id TEXT,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    learner_role TEXT NOT NULL,
    counterpart_role TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('active','submitted','cancelled')),
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    submitted_at INTEGER,
    UNIQUE(program_id,id),
    FOREIGN KEY(program_id,activity_id)
        REFERENCES learning_practical_activities(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(program_id,practice_session_id)
        REFERENCES learning_practice_sessions(program_id,id) ON DELETE SET NULL
);
CREATE INDEX learning_simulation_sessions_activity
    ON learning_simulation_sessions(program_id,activity_id,created_at DESC,id);

CREATE TABLE learning_simulation_turns (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    speaker TEXT NOT NULL CHECK(speaker IN ('learner','counterpart','coach')),
    content TEXT NOT NULL,
    citations_json TEXT NOT NULL DEFAULT '[]',
    model_name TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE(session_id,ordinal),
    FOREIGN KEY(program_id,session_id)
        REFERENCES learning_simulation_sessions(program_id,id) ON DELETE CASCADE
);

CREATE TABLE learning_simulation_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('start','turn','finish','cancel')),
    payload_hash TEXT NOT NULL,
    result_id TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,session_id)
        REFERENCES learning_simulation_sessions(program_id,id) ON DELETE CASCADE
);

-- migration: 20260930100000_learning_portability_recall
-- Portable, checksummed program packs are always previewed before application.
CREATE TABLE learning_pack_exports (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    format_version INTEGER NOT NULL CHECK(format_version >= 1),
    root_sha256 TEXT NOT NULL,
    destination_path TEXT NOT NULL,
    privacy_manifest_json TEXT NOT NULL,
    entry_manifest_json TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_pack_import_previews (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    source_path TEXT NOT NULL,
    root_sha256 TEXT NOT NULL,
    program_id TEXT NOT NULL,
    program_title TEXT NOT NULL,
    conflict_policy TEXT NOT NULL CHECK(conflict_policy IN (
        'create_copy','merge_safe','replace_after_backup'
    )),
    conflicts_json TEXT NOT NULL,
    changes_json TEXT NOT NULL,
    warnings_json TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending','applied','cancelled','stale')),
    created_at INTEGER NOT NULL,
    decided_at INTEGER
);

CREATE TABLE learning_pack_imports (
    id TEXT PRIMARY KEY,
    preview_id TEXT NOT NULL UNIQUE REFERENCES learning_pack_import_previews(id) ON DELETE RESTRICT,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    imported_program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    backup_id TEXT,
    applied_changes_json TEXT NOT NULL,
    imported_at INTEGER NOT NULL
);

-- A source may disappear from active use while immutable versions remain for
-- old citations, attempts, and exports.
ALTER TABLE learning_source_library ADD COLUMN deleted_at INTEGER;
ALTER TABLE learning_source_library ADD COLUMN deletion_reason TEXT;

-- Rebuild canonical Study cards and their children together so both scheduler
-- versions remain representable without losing review history or Studio links.
CREATE TEMP TABLE study_reviews_pre_recall AS SELECT * FROM study_reviews;
DROP TABLE study_reviews;
CREATE TEMP TABLE learning_card_drafts_pre_recall AS SELECT * FROM learning_card_drafts;
DROP TABLE learning_card_drafts;
CREATE TEMP TABLE learning_card_origins_pre_recall AS SELECT * FROM learning_card_origins;
DROP TABLE learning_card_origins;

CREATE TABLE study_cards_recall (
    id TEXT PRIMARY KEY,
    deck_id TEXT NOT NULL REFERENCES study_decks(id) ON DELETE CASCADE,
    question TEXT NOT NULL,
    answer TEXT NOT NULL,
    options_json TEXT NOT NULL,
    correct_index INTEGER NOT NULL CHECK(correct_index BETWEEN 0 AND 7),
    explanation TEXT NOT NULL,
    source_json TEXT NOT NULL,
    topic TEXT NOT NULL,
    due_at INTEGER NOT NULL,
    interval_days INTEGER NOT NULL DEFAULT 0,
    review_count INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    format TEXT NOT NULL DEFAULT 'multiple_choice'
        CHECK(format IN ('multiple_choice','question_answer')),
    scheduler_version TEXT NOT NULL DEFAULT 'expanding_v1'
        CHECK(scheduler_version IN ('expanding_v1','fsrs_6_v1'))
) STRICT;
INSERT INTO study_cards_recall(
    id,deck_id,question,answer,options_json,correct_index,explanation,source_json,
    topic,due_at,interval_days,review_count,lapses,format,scheduler_version
)
SELECT id,deck_id,question,answer,options_json,correct_index,explanation,source_json,
       topic,due_at,interval_days,review_count,lapses,format,scheduler_version
FROM study_cards;
DROP TABLE study_cards;
ALTER TABLE study_cards_recall RENAME TO study_cards;
CREATE INDEX study_cards_deck_due ON study_cards(deck_id, due_at);

-- Keep the canonical review log intact while allowing Learning Recall to
-- identify the scheduler used for each new review. Existing rows stay on the
-- Expanding v1 scheduler.
CREATE TABLE study_reviews (
    id TEXT PRIMARY KEY,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    reviewed_at INTEGER NOT NULL,
    rating TEXT NOT NULL CHECK(rating IN ('again','hard','good','easy')),
    mode TEXT NOT NULL CHECK(mode IN ('flashcard','quiz')),
    correct INTEGER,
    selected_option INTEGER,
    scheduler_version TEXT NOT NULL DEFAULT 'expanding_v1'
        CHECK(scheduler_version IN ('expanding_v1','fsrs_6_v1'))
) STRICT;
INSERT INTO study_reviews(id,card_id,reviewed_at,rating,mode,correct,selected_option,scheduler_version)
    SELECT id,card_id,reviewed_at,rating,mode,correct,selected_option,'expanding_v1'
    FROM study_reviews_pre_recall;
DROP TABLE study_reviews_pre_recall;
CREATE INDEX study_reviews_card ON study_reviews(card_id);

CREATE TABLE learning_card_drafts (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_memory(program_id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    question TEXT NOT NULL,
    answer TEXT NOT NULL,
    explanation TEXT NOT NULL,
    source_ids_json TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('generated', 'manual')),
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'accepted', 'discarded')),
    accepted_card_id TEXT REFERENCES study_cards(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);
INSERT INTO learning_card_drafts SELECT * FROM learning_card_drafts_pre_recall;
DROP TABLE learning_card_drafts_pre_recall;
CREATE INDEX learning_card_drafts_program_status
    ON learning_card_drafts(program_id, status, created_at);

CREATE TABLE learning_card_origins (
    card_id TEXT PRIMARY KEY REFERENCES study_cards(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_memory(program_id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('generated', 'manual')),
    source_ids_json TEXT NOT NULL,
    accepted_at INTEGER NOT NULL,
    FOREIGN KEY(program_id, lesson_id)
        REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
);
INSERT INTO learning_card_origins SELECT * FROM learning_card_origins_pre_recall;
DROP TABLE learning_card_origins_pre_recall;

CREATE TABLE learning_source_selectors (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    source_version_id TEXT NOT NULL,
    exact_text TEXT NOT NULL,
    prefix_text TEXT NOT NULL,
    suffix_text TEXT NOT NULL,
    start_byte INTEGER CHECK(start_byte IS NULL OR start_byte >= 0),
    end_byte INTEGER CHECK(end_byte IS NULL OR end_byte >= 0),
    candidate_count INTEGER NOT NULL CHECK(candidate_count >= 0),
    status TEXT NOT NULL CHECK(status IN ('exact','contextual','ambiguous','not_found')),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE,
    FOREIGN KEY(program_id,source_version_id)
        REFERENCES learning_source_versions(program_id,id) ON DELETE CASCADE,
    CHECK(
        (status IN ('exact','contextual') AND start_byte IS NOT NULL AND end_byte IS NOT NULL AND end_byte > start_byte)
        OR (status IN ('ambiguous','not_found') AND start_byte IS NULL AND end_byte IS NULL)
    )
);

CREATE TABLE learning_source_retrieval_index (
    program_id TEXT NOT NULL,
    source_version_id TEXT NOT NULL,
    chunk_ordinal INTEGER NOT NULL CHECK(chunk_ordinal >= 0),
    chunk_text TEXT NOT NULL,
    start_byte INTEGER NOT NULL CHECK(start_byte >= 0),
    end_byte INTEGER NOT NULL CHECK(end_byte >= start_byte),
    embedding_model TEXT,
    embedding_json TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(program_id,source_version_id,chunk_ordinal),
    FOREIGN KEY(program_id,source_version_id)
        REFERENCES learning_source_versions(program_id,id) ON DELETE CASCADE
);

-- History and duplicate suggestions are additive, keeping the canonical Study
-- tables readable by older data paths. Expanded formats use the flexible card
-- kind here until the canonical card table can be rebuilt on a major migration.
CREATE TABLE learning_recall_card_profiles (
    card_id TEXT PRIMARY KEY REFERENCES study_cards(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','question_answer','cloze','reverse','code_prediction','reconstruction'
    )),
    prompt_json TEXT NOT NULL,
    answer_json TEXT NOT NULL,
    source_version_ids_json TEXT NOT NULL DEFAULT '[]',
    scheduler_version TEXT NOT NULL CHECK(scheduler_version IN ('expanding_v1','fsrs_6_v1')),
    scheduler_state_json TEXT NOT NULL,
    content_revision INTEGER NOT NULL DEFAULT 1 CHECK(content_revision >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE learning_recall_card_versions (
    card_id TEXT NOT NULL REFERENCES learning_recall_card_profiles(card_id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','question_answer','cloze','reverse','code_prediction','reconstruction'
    )),
    prompt_json TEXT NOT NULL,
    answer_json TEXT NOT NULL,
    source_version_ids_json TEXT NOT NULL,
    change_reason TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(card_id,revision)
);

CREATE TABLE learning_recall_duplicate_suggestions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    possible_duplicate_card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    similarity REAL CHECK(similarity IS NULL OR (similarity >= 0 AND similarity <= 1)),
    status TEXT NOT NULL CHECK(status IN ('pending','confirmed','dismissed')),
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    CHECK(card_id < possible_duplicate_card_id)
);

CREATE TABLE learning_recall_scheduler_transitions (
    id TEXT PRIMARY KEY,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    review_id TEXT REFERENCES study_reviews(id) ON DELETE SET NULL,
    scheduler_version TEXT NOT NULL CHECK(scheduler_version IN ('expanding_v1','fsrs_6_v1')),
    prior_state_json TEXT NOT NULL,
    rating TEXT NOT NULL CHECK(rating IN ('again','hard','good','easy')),
    next_state_json TEXT NOT NULL,
    due_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(card_id,review_id,scheduler_version)
);

CREATE TABLE learning_recall_scheduler_migrations (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    from_version TEXT NOT NULL CHECK(from_version IN ('expanding_v1','fsrs_6_v1')),
    to_version TEXT NOT NULL CHECK(to_version IN ('expanding_v1','fsrs_6_v1')),
    prior_state_json TEXT NOT NULL,
    next_state_json TEXT NOT NULL,
    replayed_review_count INTEGER NOT NULL CHECK(replayed_review_count >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE learning_recall_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    card_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN ('save_card','decide_duplicate','change_scheduler','review')),
    payload_hash TEXT NOT NULL,
    result_id TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY(card_id) REFERENCES study_cards(id) ON DELETE CASCADE
);

CREATE TABLE learning_portability_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN (
        'export','preview_import','apply_import','cancel_import','delete_source','reimport_source',
        'create_selector','change_scheduler'
    )),
    payload_hash TEXT NOT NULL,
    result_id TEXT,
    created_at INTEGER NOT NULL
);

-- migration: 20261001090000_learning_builtin_execution
-- Add embedded execution without rewriting existing immutable container runs.
-- runtime_kind and its frozen container columns retain their original contract;
-- builtin_runtime identifies an alternative provider only when those are absent.
ALTER TABLE learning_practical_activities ADD COLUMN builtin_runtime TEXT
    CHECK(builtin_runtime IS NULL OR (builtin_runtime IN ('javascript','python') AND runtime_kind='none'));
ALTER TABLE learning_practical_runs ADD COLUMN builtin_runtime TEXT
    CHECK(builtin_runtime IS NULL OR (builtin_runtime IN ('javascript','python') AND engine IS NULL AND image_id IS NULL));
ALTER TABLE learning_practical_activities ADD COLUMN builtin_runtime_version TEXT
    CHECK((builtin_runtime IS NULL AND builtin_runtime_version IS NULL)
       OR (builtin_runtime IS NOT NULL AND builtin_runtime_version IS NOT NULL AND length(builtin_runtime_version) BETWEEN 1 AND 128));
ALTER TABLE learning_practical_runs ADD COLUMN builtin_runtime_version TEXT
    CHECK((builtin_runtime IS NULL AND builtin_runtime_version IS NULL)
       OR (builtin_runtime IS NOT NULL AND builtin_runtime_version IS NOT NULL AND length(builtin_runtime_version) BETWEEN 1 AND 128));

-- migration: 20261002090000_learning_practical_drafts
CREATE TABLE learning_practical_drafts (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    activity_id TEXT NOT NULL REFERENCES learning_practical_activities(id) ON DELETE CASCADE,
    activity_revision INTEGER NOT NULL CHECK (activity_revision >= 0),
    draft_revision INTEGER NOT NULL CHECK (draft_revision >= 0),
    files_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (program_id, activity_id, activity_revision),
    FOREIGN KEY (program_id, activity_id)
        REFERENCES learning_practical_activities(program_id, id) ON DELETE CASCADE
);

CREATE TABLE learning_practical_draft_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    activity_id TEXT NOT NULL REFERENCES learning_practical_activities(id) ON DELETE CASCADE,
    activity_revision INTEGER NOT NULL,
    payload_hash TEXT NOT NULL,
    result_revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (program_id, activity_id)
        REFERENCES learning_practical_activities(program_id, id) ON DELETE CASCADE
);

CREATE INDEX learning_practical_draft_operations_scope
    ON learning_practical_draft_operations(program_id, activity_id, activity_revision);

-- migration: 20261002100000_conversation_explorer_root
-- Explorer threads are conversations bound to a folder on disk. The column
-- holds the canonical absolute path of that folder; NULL for every other
-- conversation. Explorer lists its threads per folder, so the lookup is indexed.
ALTER TABLE conversations ADD COLUMN explorer_root TEXT;

CREATE INDEX IF NOT EXISTS idx_conversations_explorer_root
    ON conversations(explorer_root, updated_at DESC)
    WHERE explorer_root IS NOT NULL;

-- migration: 20261002110000_explorer_folders
-- The folders picked in the Explorer ("Your folders" on its start screen).
-- `root` is the canonical absolute path, as `conversations.explorer_root`
-- holds it. A row is added or touched whenever the folder's index is opened
-- and removed only when the user removes the folder. The index itself lives
-- outside this database, under <data_dir>/folder-index/.
CREATE TABLE IF NOT EXISTS explorer_folders (
    root TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    added_at TEXT NOT NULL,
    last_opened_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_explorer_folders_order
    ON explorer_folders(pinned DESC, last_opened_at DESC);

-- migration: 20261003100000_explorer_folder_settings
-- A folder's own settings in the Explorer.
--
-- `instructions` is the folder's system prompt. It stands in for the space's
-- prompt in the folder's threads, and a thread's own prompt still wins over
-- it. NULL or blank means none, and the space's prompt applies as before.
--
-- `space_id` is the space the folder's threads belong to, which decides the
-- library they search and the space memory they read. NULL is General. A
-- deleted space sends its folders back to General.
ALTER TABLE explorer_folders ADD COLUMN instructions TEXT;
ALTER TABLE explorer_folders ADD COLUMN space_id TEXT
    REFERENCES conversation_spaces(id) ON DELETE SET NULL;

-- migration: 20261004090000_learning_teaching_loop
-- Teaching criteria travel with their immutable lesson and attempt snapshots.
ALTER TABLE learning_blocks ADD COLUMN rubric_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(rubric_json));
ALTER TABLE learning_practice_sessions ADD COLUMN task_kind TEXT NOT NULL DEFAULT 'independent' CHECK (task_kind IN ('independent','guided'));
ALTER TABLE learning_practice_sessions ADD COLUMN revises_session_id TEXT REFERENCES learning_practice_sessions(id);
-- Private diagnostic keys never cross the renderer boundary.
ALTER TABLE learning_diagnostic_attempts ADD COLUMN evaluation_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(evaluation_json));
ALTER TABLE learning_diagnostic_attempts ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE learning_modules ADD COLUMN prerequisite_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(prerequisite_ids_json));
ALTER TABLE learning_modules ADD COLUMN project_json TEXT NOT NULL DEFAULT 'null' CHECK (json_valid(project_json));

-- migration: 20261004120000_learning_lesson_verification
-- Reports contain private answer-key claims: backend-only, never learner DTOs.
-- Existing lessons remain readable; all new preparation paths require a report.
CREATE TABLE learning_lesson_verifications (
    lesson_id TEXT PRIMARY KEY REFERENCES learning_lessons(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    policy TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    report_json TEXT NOT NULL CHECK(json_valid(report_json)),
    checked_at INTEGER NOT NULL
);

-- migration: 20261004140000_learning_outline_drafts
-- Preserve raw authored citations and review findings independently of ready lessons.
CREATE TABLE learning_outline_drafts (
    program_id TEXT PRIMARY KEY REFERENCES learning_programs(id) ON DELETE CASCADE,
    state_json TEXT NOT NULL CHECK(json_valid(state_json))
);
CREATE TABLE learning_outline_checkpoints (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    state_json TEXT NOT NULL CHECK(json_valid(state_json)),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, revision)
);

-- migration: 20261005170000_workspace_note_revisions
ALTER TABLE daily_notes_workspace ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;

CREATE TRIGGER workspace_note_revision
AFTER UPDATE ON daily_notes_workspace
WHEN NEW.revision = OLD.revision
BEGIN
    UPDATE daily_notes_workspace SET revision = OLD.revision + 1 WHERE id = NEW.id;
END;

-- migration: 20261006000000_learning_generation_checkpoints
-- Worker-owned receipts are separate rows so completing a claim does not
-- rewrite a whole lesson/report, and concurrent completions cannot lose updates.
CREATE TABLE learning_generation_checkpoints (
    job_id TEXT NOT NULL REFERENCES learning_generation_jobs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE,
    checkpoint_key TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (job_id, lesson_id, checkpoint_key)
);

-- migration: 20261006001000_learning_generation_activity
ALTER TABLE learning_generation_jobs ADD COLUMN activity_json TEXT
    CHECK (activity_json IS NULL OR json_valid(activity_json));

-- migration: 20261006002000_learning_generation_content_revision
-- Learner progress is independent of the teaching inputs to a long-running job.
-- Content writes advance this counter in the same transaction as the edit.
ALTER TABLE learning_programs ADD COLUMN content_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE learning_generation_jobs ADD COLUMN content_revision INTEGER;

-- An existing job has a provable baseline only if its original revision still
-- matches. A previously changed course cannot inherit an assumed approval.
UPDATE learning_generation_jobs
SET content_revision = (SELECT p.content_revision FROM learning_programs p
    WHERE p.id = learning_generation_jobs.program_id)
WHERE EXISTS (SELECT 1 FROM learning_programs p
    WHERE p.id = learning_generation_jobs.program_id
      AND p.revision = learning_generation_jobs.base_revision_number);

CREATE TRIGGER learning_program_content_changed
AFTER UPDATE OF title, goal, prior_knowledge, minutes_per_session ON learning_programs
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.id;
END;

CREATE TRIGGER learning_module_content_inserted AFTER INSERT ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.program_id;
END;
CREATE TRIGGER learning_module_content_updated AFTER UPDATE ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id IN (OLD.program_id, NEW.program_id);
END;
CREATE TRIGGER learning_module_content_deleted AFTER DELETE ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = OLD.program_id;
END;

CREATE TRIGGER learning_lesson_content_inserted AFTER INSERT ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.program_id;
END;
CREATE TRIGGER learning_lesson_content_updated
AFTER UPDATE OF program_id, module_id, ordinal, title, objective, estimated_minutes, preparation, curriculum_state ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id IN (OLD.program_id, NEW.program_id);
END;
CREATE TRIGGER learning_lesson_content_deleted AFTER DELETE ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = OLD.program_id;
END;

CREATE TRIGGER learning_block_content_inserted AFTER INSERT ON learning_blocks
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id = (SELECT program_id FROM learning_lessons WHERE id = NEW.lesson_id);
END;
CREATE TRIGGER learning_block_content_updated AFTER UPDATE ON learning_blocks
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT program_id FROM learning_lessons WHERE id IN (OLD.lesson_id, NEW.lesson_id));
END;
CREATE TRIGGER learning_block_content_deleted AFTER DELETE ON learning_blocks
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id = (SELECT program_id FROM learning_lessons WHERE id = OLD.lesson_id);
END;

CREATE TRIGGER learning_question_content_inserted AFTER INSERT ON learning_questions
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT program_id FROM learning_lessons WHERE id = NEW.lesson_id);
END;
CREATE TRIGGER learning_question_content_updated AFTER UPDATE ON learning_questions
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT program_id FROM learning_lessons WHERE id IN (OLD.lesson_id, NEW.lesson_id));
END;
CREATE TRIGGER learning_question_content_deleted AFTER DELETE ON learning_questions
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id = (SELECT program_id FROM learning_lessons WHERE id = OLD.lesson_id);
END;

CREATE TRIGGER learning_answer_content_inserted AFTER INSERT ON learning_answer_keys
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT l.program_id FROM learning_questions q JOIN learning_lessons l ON l.id = q.lesson_id WHERE q.id = NEW.question_id);
END;
CREATE TRIGGER learning_answer_content_updated AFTER UPDATE ON learning_answer_keys
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT l.program_id FROM learning_questions q JOIN learning_lessons l ON l.id = q.lesson_id WHERE q.id IN (OLD.question_id, NEW.question_id));
END;
CREATE TRIGGER learning_answer_content_deleted AFTER DELETE ON learning_answer_keys
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT l.program_id FROM learning_questions q JOIN learning_lessons l ON l.id = q.lesson_id WHERE q.id = OLD.question_id);
END;

-- migration: 20261006003000_conversation_tangents
-- A tangent uses the ordinary transcript and generation pipeline, but belongs
-- to a conversation until explicitly promoted. Deleting a parent deletes its
-- tangents; deleting an anchor message leaves the captured passage intact.
ALTER TABLE conversations ADD COLUMN tangent_parent_id TEXT
    REFERENCES conversations(id) ON DELETE CASCADE;
ALTER TABLE conversations ADD COLUMN tangent_selection TEXT;
ALTER TABLE conversations ADD COLUMN tangent_context_message_count INTEGER NOT NULL DEFAULT 0;

CREATE INDEX idx_conversations_tangent_parent
    ON conversations(tangent_parent_id, updated_at DESC);

-- migration: 20261006004000_learning_generation_reconnect
-- A disconnected model request is deferred work, not a failed lesson review.
-- Keep the next delivery time with the outbox so sleep/restart preserves it.
ALTER TABLE learning_generation_jobs ADD COLUMN retry_not_before INTEGER;
ALTER TABLE learning_generation_jobs ADD COLUMN retry_count INTEGER NOT NULL DEFAULT 0
    CHECK (retry_count >= 0);

-- migration: 20261009120000_drop_custom_collection_import_receipts
-- The renderer no longer migrates browser-stored collections, so nothing
-- reads or writes the import receipts.
DROP TABLE IF EXISTS custom_collection_import_receipts;

-- migration: 20261009130000_explorer_folder_last_thread
-- The thread a folder's chat column last showed, so reopening the folder
-- lands on it. Kept with the folder's row rather than in the renderer so a
-- backup or restore carries it. Deleting the thread clears it, and the
-- Explorer then opens the folder's most recent thread instead.
ALTER TABLE explorer_folders ADD COLUMN last_thread_id TEXT
    REFERENCES conversations(id) ON DELETE SET NULL;

-- migration: 20261009131000_journal_entry_pins
-- An entry pinned in a journal stays at the top of that journal's list.
-- The pin belongs to the entry, not the conversation: the same chat can be
-- pinned in one journal and not in another, and a journal pin is not the
-- Chat sidebar's pin. NULL is unpinned.
ALTER TABLE journal_conversation_entries ADD COLUMN pinned_at TEXT;

-- migration: 20261009140000_jobs
-- Durable background work for every feature. Only shared::runtime::jobs writes
-- these tables; a feature keeps its own facts about a job in a side table
-- keyed by job_id. Lesson jobs saved under the old learning tables are not
-- carried over: their courses keep their published lessons and outlines.
DROP TABLE learning_generation_checkpoints;
DROP TABLE learning_generation_job_events;
DROP TABLE learning_generation_jobs;

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(length(kind) > 0),
    subject_id TEXT,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN (
        'pending','running','completed','failed','cancelled','interrupted'
    )),
    requested_json TEXT NOT NULL CHECK(json_valid(requested_json)),
    progress_current INTEGER NOT NULL DEFAULT 0 CHECK(progress_current >= 0),
    progress_total INTEGER NOT NULL CHECK(progress_total >= 1),
    progress_message TEXT NOT NULL,
    activity_json TEXT CHECK(activity_json IS NULL OR json_valid(activity_json)),
    staged_result_json TEXT CHECK(staged_result_json IS NULL OR json_valid(staged_result_json)),
    result_ref TEXT,
    error_code TEXT,
    error_message TEXT,
    retry_of_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    retry_count INTEGER NOT NULL DEFAULT 0 CHECK(retry_count >= 0),
    retry_not_before INTEGER,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER,
    heartbeat_at INTEGER,
    CHECK(progress_current <= progress_total),
    CHECK(
        (status IN ('pending','running') AND finished_at IS NULL)
        OR (status NOT IN ('pending','running') AND finished_at IS NOT NULL)
    ),
    CHECK(status!='completed' OR result_ref IS NOT NULL)
);
CREATE INDEX jobs_subject ON jobs(kind,subject_id,created_at DESC,id);
CREATE INDEX jobs_status ON jobs(status,kind);
CREATE INDEX jobs_retry_of ON jobs(retry_of_job_id);

CREATE TABLE job_events (
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    status TEXT NOT NULL CHECK(status IN (
        'pending','running','completed','failed','cancelled','interrupted'
    )),
    progress_current INTEGER NOT NULL CHECK(progress_current >= 0),
    message TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(job_id,ordinal)
);

-- Worker-owned receipts are separate rows so completing one step does not
-- rewrite the others, and concurrent completions cannot lose updates.
CREATE TABLE job_checkpoints (
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    data_json TEXT NOT NULL CHECK(json_valid(data_json)),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(job_id,key)
);

-- Learning's facts about a lesson job: the course it prepares and the
-- revisions it was requested against.
CREATE TABLE learning_jobs (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    base_revision_number INTEGER NOT NULL DEFAULT 0 CHECK(base_revision_number >= 0),
    content_revision INTEGER
);
CREATE INDEX learning_jobs_program ON learning_jobs(program_id);

-- Deleting a course removes its jobs, with their events and checkpoints.
CREATE TRIGGER learning_program_jobs_deleted BEFORE DELETE ON learning_programs
BEGIN
    DELETE FROM jobs WHERE id IN (SELECT job_id FROM learning_jobs WHERE program_id = OLD.id);
END;

-- migration: 20261009150000_learning_consolidation
-- One idempotency ledger replaces the thirteen per-workflow operation tables.
-- `scope` names the workflow, `subject_id` the entity a request targets and
-- `result_json` what the first attempt produced. Ledger rows are retry keys,
-- not history, so the old rows are not carried over.
CREATE TABLE learning_operations (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT REFERENCES learning_programs(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    kind TEXT NOT NULL,
    subject_id TEXT,
    payload_hash TEXT NOT NULL,
    result_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX learning_operations_program
    ON learning_operations(program_id, scope, created_at);

-- Refresh checks keep their own operation ID but no longer hang off a ledger
-- table, so they survive the ledger's replacement.
CREATE TEMP TABLE learning_source_refresh_checks_pre_ledger AS
    SELECT * FROM learning_source_refresh_checks;
DROP TABLE learning_source_refresh_checks;
CREATE TABLE learning_source_refresh_checks (
    operation_id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('unchanged','update_available','failed')),
    checked_at INTEGER NOT NULL,
    active_digest TEXT,
    pending_version_id TEXT,
    message TEXT,
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE
);
INSERT INTO learning_source_refresh_checks
    SELECT * FROM learning_source_refresh_checks_pre_ledger;
DROP TABLE learning_source_refresh_checks_pre_ledger;
CREATE INDEX learning_source_checks_history
    ON learning_source_refresh_checks(program_id,source_id,checked_at DESC);

DROP TABLE learning_assessment_operations;
DROP TABLE learning_canvas_operations;
DROP TABLE learning_curriculum_operations;
DROP TABLE learning_diagnostic_operations;
DROP TABLE learning_portability_operations;
DROP TABLE learning_practical_activity_operations;
DROP TABLE learning_practical_draft_operations;
DROP TABLE learning_practical_run_operations;
DROP TABLE learning_practice_operations;
DROP TABLE learning_recall_operations;
DROP TABLE learning_runtime_profile_operations;
DROP TABLE learning_simulation_operations;
DROP TABLE learning_source_operations;

-- Study folds into Learning Recall and FSRS 6 becomes the only scheduler. The
-- FSRS memory moves onto the canonical card row, so a deck card and a program
-- recall card are scheduled by the same columns.
ALTER TABLE study_cards ADD COLUMN stability REAL;
ALTER TABLE study_cards ADD COLUMN difficulty REAL;
ALTER TABLE study_cards ADD COLUMN last_reviewed_at INTEGER;

-- Cards already on FSRS keep their memory.
UPDATE study_cards SET
    stability = (SELECT json_extract(p.scheduler_state_json, '$.stability')
                 FROM learning_recall_card_profiles p WHERE p.card_id = study_cards.id),
    difficulty = (SELECT json_extract(p.scheduler_state_json, '$.difficulty')
                  FROM learning_recall_card_profiles p WHERE p.card_id = study_cards.id),
    last_reviewed_at = (SELECT json_extract(p.scheduler_state_json, '$.last_reviewed_at')
                        FROM learning_recall_card_profiles p WHERE p.card_id = study_cards.id)
WHERE scheduler_version = 'fsrs_6_v1';

-- Cards on the retired expanding scheduler start FSRS as new cards: no memory,
-- their current due date, and their review history and counts kept.
UPDATE study_cards SET
    stability = NULL,
    difficulty = NULL,
    last_reviewed_at = (SELECT max(r.reviewed_at) FROM study_reviews r WHERE r.card_id = study_cards.id)
WHERE scheduler_version = 'expanding_v1';

ALTER TABLE study_cards DROP COLUMN scheduler_version;
ALTER TABLE study_reviews DROP COLUMN scheduler_version;
ALTER TABLE learning_recall_card_profiles DROP COLUMN scheduler_version;
ALTER TABLE learning_recall_card_profiles DROP COLUMN scheduler_state_json;
DROP TABLE learning_recall_scheduler_transitions;
DROP TABLE learning_recall_scheduler_migrations;

-- Learning ranks document snapshots through the library's own chunks and
-- vectors, and everything else by keyword, so its private vector table goes.
DROP TABLE learning_source_retrieval_index;

-- migration: 20261009160000_batch_import_jobs
-- A batch import is a job: the job runtime owns its status, progress,
-- cancellation, retry and recovery. These rows are the import's own facts,
-- one per file or URL, keyed by the job. A retry moves them to the new
-- attempt. Batch history saved under the old tables is not carried over.
DROP TABLE batch_job_items;
DROP TABLE batch_jobs;

CREATE TABLE batch_import_items (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    target TEXT NOT NULL CHECK(length(target) > 0),
    document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    status TEXT NOT NULL CHECK(status IN ('pending','processing','completed','failed','cancelled')),
    error_message TEXT,
    processed_at INTEGER,
    UNIQUE(job_id, position)
) STRICT;
CREATE INDEX batch_import_items_job_status ON batch_import_items(job_id, status, position);
CREATE INDEX batch_import_items_document ON batch_import_items(document_id) WHERE document_id IS NOT NULL;

-- migration: 20261012090000_fts_header_column
-- The chunk's context prefix (heading tail, title, file name …) gets its own
-- column in both chunk indexes instead of being concatenated into `content`.
--
-- The prefix was already indexed: the triggers wrote
-- `COALESCE(contextualized_content, content)`, which is prefix + body. As part
-- of the body it carried the body's weight and counted towards the body's
-- length, so a title word could not be weighted apart from a passage word. A
-- separate column lets `bm25()` weigh it on its own (see
-- `search::engine::fts_query::HEADER_BM25_WEIGHT`). It is declared after
-- `content` so a weight list written for this layout leaves a two-column table
-- scoring exactly as before: FTS5 ignores weights past the last column.
--
-- FTS5 cannot add a column in place, so both tables are dropped, recreated
-- and refilled from `text_chunks` here. The refill is the rebuild; nothing
-- else has to notice the change.

DROP TRIGGER IF EXISTS chunks_fts_insert;
DROP TRIGGER IF EXISTS chunks_fts_update;
DROP TRIGGER IF EXISTS chunks_fts_delete;
DROP TABLE IF EXISTS chunks_fts;
DROP TABLE IF EXISTS chunks_trigram;

CREATE VIRTUAL TABLE chunks_fts USING fts5(
    chunk_id UNINDEXED,
    content,
    header,
    tokenize='porter unicode61 remove_diacritics 2'
);

CREATE VIRTUAL TABLE chunks_trigram USING fts5(
    chunk_id UNINDEXED,
    content,
    header,
    tokenize='trigram'
);

-- Both chunk indexes are written together: a query that reaches only one of
-- them must not see a different corpus.
CREATE TRIGGER chunks_fts_insert AFTER INSERT ON text_chunks BEGIN
  INSERT INTO chunks_fts(chunk_id, content, header) VALUES(new.id, new.content, new.context_prefix);
  INSERT INTO chunks_trigram(chunk_id, content, header) VALUES(new.id, new.content, new.context_prefix);
END;

CREATE TRIGGER chunks_fts_update AFTER UPDATE ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE chunk_id = old.id;
  DELETE FROM chunks_trigram WHERE chunk_id = old.id;
  INSERT INTO chunks_fts(chunk_id, content, header) VALUES(new.id, new.content, new.context_prefix);
  INSERT INTO chunks_trigram(chunk_id, content, header) VALUES(new.id, new.content, new.context_prefix);
END;

CREATE TRIGGER chunks_fts_delete
AFTER DELETE ON text_chunks
BEGIN
    DELETE FROM chunks_fts WHERE chunk_id = old.id;
    DELETE FROM chunks_trigram WHERE chunk_id = old.id;
END;

INSERT INTO chunks_fts(chunk_id, content, header)
SELECT id, content, context_prefix FROM text_chunks;

INSERT INTO chunks_trigram(chunk_id, content, header)
SELECT id, content, context_prefix FROM text_chunks;

-- migration: 20261013170000_chunk_ocr_flag
-- Marks a chunk whose text was read off a scanned page by OCR rather than
-- taken from the PDF's text layer, so the prompt and the evidence card can say
-- that odd characters in it may be recognition errors.
--
-- The flag is per chunk, not per document: `embedding_input::structure_spans`
-- never lets a span cross a page boundary, so every chunk belongs to exactly
-- one page, and a mixed PDF marks only the chunks cut from its scanned pages.
--
-- Re-indexing replaces a document's chunks (`save_chunks` deletes them first),
-- so the flag is written fresh from each extraction and needs no reset step.
ALTER TABLE text_chunks ADD COLUMN from_ocr BOOLEAN NOT NULL DEFAULT 0 CHECK (from_ocr IN (0, 1));

-- migration: 20261013200000_web_page_snapshots
-- Frozen web snapshots: one self-contained, inert HTML copy of a cited page
-- per (conversation, normalized URL). The file lives at
-- ~/.lattice/web-snapshots/<id>.html; sha256 and byte_size are written in the
-- same transaction that flips status to 'ready'.
-- Design: docs/design/2026-10-13-frozen-web-snapshots.md §7.
CREATE TABLE web_page_snapshots (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    normalized_url TEXT NOT NULL,
    requested_url TEXT NOT NULL,
    final_url TEXT,
    title TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending','ready','failed')),
    method TEXT CHECK (method IS NULL OR method IN ('http','browser')),
    captured_at TEXT,
    byte_size INTEGER,
    sha256 TEXT,
    resource_count INTEGER NOT NULL DEFAULT 0,
    missing_resource_count INTEGER NOT NULL DEFAULT 0,
    partial INTEGER NOT NULL DEFAULT 0,
    partial_reasons TEXT,
    error_code TEXT,
    error_message TEXT,
    favicon_data_url TEXT,
    job_id TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (conversation_id, normalized_url)
);
CREATE INDEX idx_web_page_snapshots_conversation ON web_page_snapshots(conversation_id);

-- migration: 20261014090000_outline_evidence_rebuild
-- Course-outline evidence rebuild (docs/design/2026-10-14-outline-evidence-rebuild.md).
-- Draft programs carry the old mandatory-citation findings and quote issues in
-- their state_json. Pre-release: delete them rather than translate them. Every
-- draft table, source table and the source library cascade from
-- learning_programs, and the production pool enables foreign keys.
DELETE FROM learning_programs WHERE status = 'draft';

-- migration: 20261014150000_drop_audit_log
-- Drops the local audit log. Its sink created these tables itself at startup
-- (no migration ever did), recorded only redacted action names and outcomes,
-- and nothing read them back. The audit module is gone, so nothing writes or
-- prunes them now either. Dropping `audit_events` also drops its two
-- row-count triggers.
DROP TABLE IF EXISTS audit_events;
DROP TABLE IF EXISTS audit_retention_state;
DROP TABLE IF EXISTS audit_schema_metadata;

-- migration: 20261015120000_document_chunk_stats
-- How many indexed passages each document has and how many characters they
-- hold, kept by triggers as chunks come and go. A chat turn reads the mean
-- passage length of its scope to size how deep retrieval reads; averaging
-- LENGTH(content) over every chunk in scope on every turn grew with the
-- library and bound one variable per document.
CREATE TABLE IF NOT EXISTS document_chunk_stats (
    document_id TEXT PRIMARY KEY NOT NULL,
    chunks INTEGER NOT NULL DEFAULT 0,
    content_chars INTEGER NOT NULL DEFAULT 0
);

INSERT INTO document_chunk_stats (document_id, chunks, content_chars)
SELECT document_id, COUNT(*), SUM(LENGTH(content))
FROM text_chunks
GROUP BY document_id;

CREATE TRIGGER IF NOT EXISTS text_chunks_stats_insert
AFTER INSERT ON text_chunks
BEGIN
    INSERT INTO document_chunk_stats (document_id, chunks, content_chars)
    VALUES (NEW.document_id, 1, LENGTH(NEW.content))
    ON CONFLICT(document_id) DO UPDATE SET
        chunks = chunks + 1,
        content_chars = content_chars + LENGTH(NEW.content);
END;

CREATE TRIGGER IF NOT EXISTS text_chunks_stats_delete
AFTER DELETE ON text_chunks
BEGIN
    UPDATE document_chunk_stats
    SET chunks = chunks - 1,
        content_chars = content_chars - LENGTH(OLD.content)
    WHERE document_id = OLD.document_id;
    DELETE FROM document_chunk_stats
    WHERE document_id = OLD.document_id AND chunks <= 0;
END;

CREATE TRIGGER IF NOT EXISTS text_chunks_stats_update
AFTER UPDATE OF content, document_id ON text_chunks
BEGIN
    UPDATE document_chunk_stats
    SET chunks = chunks - 1,
        content_chars = content_chars - LENGTH(OLD.content)
    WHERE document_id = OLD.document_id;
    INSERT INTO document_chunk_stats (document_id, chunks, content_chars)
    VALUES (NEW.document_id, 1, LENGTH(NEW.content))
    ON CONFLICT(document_id) DO UPDATE SET
        chunks = chunks + 1,
        content_chars = content_chars + LENGTH(NEW.content);
    DELETE FROM document_chunk_stats
    WHERE document_id = OLD.document_id AND chunks <= 0;
END;

-- migration: 20261015190000_summary_work_progress
-- Model calls a summary run has finished, kept until the document's summaries
-- are published. A run does a bounded amount of model work and then yields to
-- other documents; the next run resumes from here instead of starting over.
-- Rows of an older revision of the document are ignored and replaced.
CREATE TABLE summary_work_progress (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    call_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    summary_text TEXT NOT NULL,
    PRIMARY KEY (document_id, call_id)
);

-- migration: 20261016000000_learning_tangents
CREATE TABLE learning_tangents (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    module_id TEXT NOT NULL,
    lesson_id TEXT NOT NULL,
    section_index INTEGER,
    section_title TEXT,
    selected_text TEXT NOT NULL,
    context_message_count INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_learning_tangents_program
    ON learning_tangents(program_id, created_at DESC);

CREATE INDEX idx_learning_tangents_lesson
    ON learning_tangents(program_id, lesson_id, created_at DESC);

-- migration: 20261016100000_learning_delete_cascades
-- Deleting a course removes everything under it. Assessment rows that point at
-- outcomes, blueprints, candidates and form items, and the self-references in
-- curriculum revisions and practice sessions, used RESTRICT / NO ACTION, so a
-- course delete failed once assessment or revision data existed.
--
-- Only ON DELETE actions change, which SQLite keeps in the schema text and not
-- in table pages. sqlx-sqlite 0.8.6 runs every migration inside a transaction
-- (it ignores `-- no-transaction`), where PRAGMA foreign_keys=OFF is a no-op, so
-- the 12-step copy/drop/rename rebuild would cascade-delete child rows on DROP
-- or fail on RESTRICT. This uses SQLite's documented in-place procedure for
-- constraint-only changes instead (lang_altertable.html#otheralter): edit the
-- stored CREATE TABLE text, reload this connection's schema, and bump the
-- schema cookie so pooled connections reload too. No row is copied or moved.

PRAGMA writable_schema = ON;

UPDATE sqlite_schema
SET sql = replace(sql, 'ON DELETE RESTRICT', 'ON DELETE CASCADE')
WHERE type = 'table' AND name IN (
    'learning_assessment_blueprint_slots',
    'learning_assessment_candidates',
    'learning_assessment_candidate_outcomes',
    'learning_assessment_forms',
    'learning_assessment_form_items',
    'learning_assessment_form_item_outcomes',
    'learning_assessment_item_results'
);

UPDATE sqlite_schema
SET sql = replace(sql, 'ON DELETE RESTRICT', 'ON DELETE SET NULL')
WHERE type = 'table' AND name = 'learning_curriculum_revisions';

UPDATE sqlite_schema
SET sql = replace(
    sql,
    'revises_session_id TEXT REFERENCES learning_practice_sessions(id)',
    'revises_session_id TEXT REFERENCES learning_practice_sessions(id) ON DELETE SET NULL'
)
WHERE type = 'table' AND name = 'learning_practice_sessions'
  AND sql NOT LIKE '%revises_session_id TEXT REFERENCES learning_practice_sessions(id) ON DELETE%';

-- RESET turns writable_schema off and reparses the edited schema; a syntax
-- error fails the migration here and the transaction rolls the edit back.
PRAGMA writable_schema = RESET;

-- Fail (and roll back) unless every intended action is now in force. The
-- CREATE/DROP of a main-schema table also bumps the schema cookie.
CREATE TABLE _lattice_delete_cascades_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _lattice_delete_cascades_guard (ok)
SELECT
    (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_blueprint_slots') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_candidates') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_candidate_outcomes') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_forms') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_form_items') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_form_item_outcomes') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_item_results') WHERE on_delete = 'RESTRICT')
  + (SELECT count(*) FROM pragma_foreign_key_list('learning_curriculum_revisions') WHERE on_delete = 'RESTRICT')
  = 0
  AND (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_form_items')
       WHERE "table" IN ('learning_assessment_candidates', 'learning_outcome_definitions')
         AND on_delete = 'CASCADE') = 2
  AND (SELECT on_delete FROM pragma_foreign_key_list('learning_curriculum_revisions')
       WHERE "from" = 'predecessor_id') = 'SET NULL'
  AND (SELECT on_delete FROM pragma_foreign_key_list('learning_practice_sessions')
       WHERE "from" = 'revises_session_id') = 'SET NULL';
DROP TABLE _lattice_delete_cascades_guard;

-- migration: 20261016120000_model_choice_and_learning_role
-- A chat's own model choice. NULL means "the Settings default, live".
-- Otherwise a ModelRef as JSON: {"kind":"local","model_id":"..."} etc.
-- The Learning role needs no column: it is `llm.learning_model` in Settings.
ALTER TABLE conversations ADD COLUMN model_choice TEXT;

-- The old column recorded the frontend's guess at creation and was never
-- read by a turn. Provenance now lives on each assistant message.
ALTER TABLE conversations DROP COLUMN model_name;

-- The per-space default model was a third tier nothing resolved from.
-- Resolution is: request override > chat choice > Settings default.
ALTER TABLE conversation_spaces DROP COLUMN default_model_name;
ALTER TABLE journals DROP COLUMN default_model_name;

-- migration: 20261017120000_chat_images
-- Pictures an assistant answer shows inline. The file lives at
-- ~/.lattice/chat-images/<id>.<ext>; sha256 is checked on every read.
-- message_id is NULL while the turn that fetched the picture is still running;
-- the row is then leased by request_id and attached when the answer persists.
-- Design: docs/design/2026-10-17-chat-images-and-diagrams.md §7.5–7.6.
CREATE TABLE chat_images (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    message_id TEXT REFERENCES conversation_messages(id) ON DELETE CASCADE,
    ref TEXT NOT NULL,
    ext TEXT NOT NULL CHECK (ext IN ('jpg','png','gif','webp')),
    mime TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    byte_size INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    caption TEXT NOT NULL,
    source_url TEXT NOT NULL,
    source_title TEXT,
    image_url TEXT NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('wikimedia_commons','page')),
    license TEXT,
    attribution TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (request_id, ref)
);
CREATE INDEX idx_chat_images_message ON chat_images(message_id);
CREATE INDEX idx_chat_images_conversation ON chat_images(conversation_id);
CREATE INDEX idx_chat_images_request ON chat_images(request_id);

-- migration: 20261017130000_learning_module_test_coverage
-- How much of its module a module test covered: the lessons whose questions it
-- asked, out of the module's lessons when it was taken. A module test may be
-- taken before every lesson is prepared. Practice and quiz attempts leave both NULL.
ALTER TABLE learning_attempts ADD COLUMN covered_lessons INTEGER;
ALTER TABLE learning_attempts ADD COLUMN module_lessons INTEGER;

-- migration: 20261017150000_lesson_claim_reviews
-- Lesson claim review: the per-lesson review row, every claim with its
-- replayed state, and the append-only audit trail of what the machine and
-- the user did about it. Also the source provenance and frozen snapshot of
-- user-supplied evidence, the per-course Verifier audit opt-in and its
-- audits, and the labelled examples that measure the local checker.
-- Plain CREATE TABLE and ADD COLUMN only: no existing table is rebuilt and
-- no existing CHECK changes ("needs your review" is a completed job plus a
-- review row). The learning_programs triggers name their columns, so the
-- added columns do not touch content_revision.
-- Design: docs/design/2026-10-16-lesson-claim-review.md §7.1, §14.7, §15.

CREATE TABLE learning_lesson_reviews (
    lesson_id TEXT PRIMARY KEY REFERENCES learning_lessons(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK(state IN ('verifying','needs_review','stopped','ready')),
    revision INTEGER NOT NULL DEFAULT 0,
    draft_sha256 TEXT NOT NULL,
    checker_model TEXT NOT NULL,
    stop_reason_json TEXT CHECK(stop_reason_json IS NULL OR json_valid(stop_reason_json)),
    opened_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE learning_lesson_claims (
    claim_id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES learning_lesson_reviews(lesson_id) ON DELETE CASCADE,
    unit_index INTEGER NOT NULL,
    unit_kind TEXT NOT NULL CHECK(unit_kind IN ('block','question','answer_key')),
    field TEXT NOT NULL,
    quote TEXT NOT NULL,
    span_start INTEGER,
    span_end INTEGER,
    statement TEXT NOT NULL,
    -- ClaimState, replayed from the events on load; stored for listing.
    state_json TEXT NOT NULL CHECK(json_valid(state_json)),
    evidence_fingerprint TEXT,
    verdict_kind TEXT,
    reason TEXT,
    -- The passages compared (EvidenceSeen) and the texts shown.
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json)),
    updated_at INTEGER NOT NULL
);
CREATE INDEX learning_lesson_claims_lesson ON learning_lesson_claims(lesson_id, unit_index);

CREATE TABLE learning_lesson_claim_events (
    claim_id TEXT NOT NULL REFERENCES learning_lesson_claims(claim_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    actor TEXT NOT NULL CHECK(actor IN ('machine','user')),
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
    job_id TEXT,
    at INTEGER NOT NULL,
    PRIMARY KEY(claim_id, ordinal)
);

-- Rows that predate provenance read 'research', which is wrong for sources
-- the user added before this change; pre-release data may be deleted.
ALTER TABLE learning_source_library ADD COLUMN added_by TEXT NOT NULL DEFAULT 'research'
    CHECK(added_by IN ('user','research','outline','import','verifier'));
ALTER TABLE learning_source_versions ADD COLUMN snapshot_hash TEXT;

-- Verifier audit, opt-in per course (§14.2), with the consent's provider.
ALTER TABLE learning_programs ADD COLUMN verifier_audit TEXT NOT NULL DEFAULT 'off'
    CHECK(verifier_audit IN ('off','on'));
ALTER TABLE learning_programs ADD COLUMN verifier_web_search INTEGER NOT NULL DEFAULT 0
    CHECK(verifier_web_search IN (0,1));
ALTER TABLE learning_programs ADD COLUMN verifier_consent_at INTEGER;
ALTER TABLE learning_programs ADD COLUMN verifier_consent_provider TEXT;

CREATE TABLE learning_lesson_audits (
    lesson_id TEXT NOT NULL REFERENCES learning_lesson_reviews(lesson_id) ON DELETE CASCADE,
    draft_sha256 TEXT NOT NULL,
    verifier_model TEXT NOT NULL,
    policy TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('running','completed','stopped')),
    batches_json TEXT NOT NULL CHECK(json_valid(batches_json)),
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    PRIMARY KEY(lesson_id, draft_sha256, verifier_model)
);

-- Every human verdict and audit disagreement, as a labelled example of the
-- local checker (§15). Kept when the lesson or claim goes; only the course
-- takes its examples with it.
CREATE TABLE learning_checker_examples (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    claim_id TEXT NOT NULL,
    checker_model TEXT NOT NULL,
    context_window INTEGER NOT NULL,
    policy TEXT NOT NULL,
    claim TEXT NOT NULL,
    passages_json TEXT NOT NULL CHECK(json_valid(passages_json)),
    local_verdict TEXT NOT NULL,
    label TEXT NOT NULL CHECK(label IN ('true','false','retrieval_miss')),
    label_source TEXT NOT NULL CHECK(label_source IN (
        'user_confirm','user_remove','user_edit','evidence_added','verifier_agree','verifier_disagree'
    )),
    at INTEGER NOT NULL
);
CREATE INDEX learning_checker_examples_model ON learning_checker_examples(checker_model, at);

-- migration: 20261018090000_chat_image_attachments
-- Pictures the reader attaches to a message, beside the ones an answer shows.
-- An attached picture has no web source, so source_url and image_url become
-- nullable; origin gains 'attachment'; original_name keeps the file name the
-- reader attached (file names on disk are always <id>.<ext>).
-- A draft row (request_id 'draft:<ulid>') is leased to the composer that
-- staged it until a user message claims it.
-- Design: docs/design/2026-10-17-chat-vision.md §10.4.
--
-- No table references chat_images, so the copy/drop/rename rebuild cannot
-- cascade into child rows, even with foreign keys enforced inside the
-- migration's transaction.

CREATE TABLE chat_images_new (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    message_id TEXT REFERENCES conversation_messages(id) ON DELETE CASCADE,
    ref TEXT NOT NULL,
    ext TEXT NOT NULL CHECK (ext IN ('jpg','png','gif','webp')),
    mime TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    byte_size INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    caption TEXT NOT NULL,
    source_url TEXT,
    source_title TEXT,
    image_url TEXT,
    origin TEXT NOT NULL CHECK (origin IN ('wikimedia_commons','page','attachment')),
    license TEXT,
    attribution TEXT,
    original_name TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (request_id, ref)
);

INSERT INTO chat_images_new (id, conversation_id, request_id, message_id, ref, ext, mime,
    sha256, byte_size, width, height, caption, source_url, source_title, image_url, origin,
    license, attribution, original_name, created_at)
SELECT id, conversation_id, request_id, message_id, ref, ext, mime, sha256, byte_size, width,
    height, caption, source_url, source_title, image_url, origin, license, attribution, NULL,
    created_at
FROM chat_images;

DROP TABLE chat_images;
ALTER TABLE chat_images_new RENAME TO chat_images;

CREATE INDEX idx_chat_images_message ON chat_images(message_id);
CREATE INDEX idx_chat_images_conversation ON chat_images(conversation_id);
CREATE INDEX idx_chat_images_request ON chat_images(request_id);

-- migration: 20261018120000_source_provenance_and_trust
-- Source provenance and trust: what capture read about each source version,
-- the three cached model judgements, the provenance graph between versions,
-- the user's trust overrides, and the labelled outcomes that calibrate the
-- sufficiency bars. New tables only: no existing table is rebuilt and no
-- existing CHECK changes. A source version is keyed by (program_id, id), so
-- every reference to one is a composite foreign key.
-- Column vocabularies are the serde names of the lattice-core enums
-- (domain::provenance); a test checks each list against `ALL`.
-- Design: docs/design/2026-10-18-source-provenance-and-trust.md §16 and its
-- P3 as-built notes.

-- What capture recorded about one source version, in the version's own
-- transaction; re-extractable from the snapshot when one exists.
CREATE TABLE source_provenance (
    program_id TEXT NOT NULL,
    source_version_id TEXT NOT NULL,
    origin_key TEXT NOT NULL,
    -- Origin::site(): the registrable domain, else the host; NULL for files
    -- and pasted text. Site overrides are keyed by it.
    site TEXT,
    origin_json TEXT NOT NULL CHECK(json_valid(origin_json)),
    canonical_url TEXT,
    signals_json TEXT NOT NULL CHECK(json_valid(signals_json)),
    signals_sha256 TEXT NOT NULL,
    -- The MinHash sketch: 128 values, each a little-endian u32 (4 bytes).
    sketch BLOB NOT NULL CHECK(length(sketch) = 128 * 4),
    links_json TEXT NOT NULL CHECK(json_valid(links_json)),
    extracted_from TEXT NOT NULL
        CHECK(extracted_from IN ('fetch','browser_reader','snapshot','library','text')),
    extraction_version TEXT NOT NULL,
    extracted_at INTEGER NOT NULL,
    PRIMARY KEY(source_version_id, program_id),
    FOREIGN KEY(program_id, source_version_id)
        REFERENCES learning_source_versions(program_id, id) ON DELETE CASCADE
);
CREATE INDEX source_provenance_origin ON source_provenance(program_id, origin_key);
CREATE INDEX source_provenance_site ON source_provenance(site);
CREATE INDEX source_provenance_signals ON source_provenance(signals_sha256);

-- Judgement #1, keyed by what it judged, so identical signals anywhere share
-- it.
CREATE TABLE source_standing_assessments (
    signals_sha256 TEXT NOT NULL,
    policy TEXT NOT NULL,
    model TEXT NOT NULL,
    standing TEXT NOT NULL CHECK(standing IN ('institutional','identified','community','unknown')),
    judgement_json TEXT NOT NULL CHECK(json_valid(judgement_json)),
    input_tokens INTEGER NOT NULL CHECK(input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK(output_tokens >= 0),
    assessed_at INTEGER NOT NULL,
    PRIMARY KEY(signals_sha256, policy, model)
);

-- Judgement #2, per course, origin and subject. `input_sha256` is the rest
-- of the judgement's cache key (what the call was shown).
CREATE TABLE source_subject_authority (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    origin_key TEXT NOT NULL,
    subject_key TEXT NOT NULL,
    policy TEXT NOT NULL,
    model TEXT NOT NULL,
    input_sha256 TEXT NOT NULL,
    relation TEXT NOT NULL CHECK(relation IN ('owner','affiliated','independent','unknown')),
    judgement_json TEXT NOT NULL CHECK(json_valid(judgement_json)),
    input_tokens INTEGER NOT NULL CHECK(input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK(output_tokens >= 0),
    assessed_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, origin_key, subject_key, policy, model)
);

-- Judgement #3, per claim. The key hashes the statement with the subject
-- classes the call was offered (claim_profile_key), so it is not the
-- statement's own hash.
CREATE TABLE claim_profiles (
    input_sha256 TEXT NOT NULL,
    policy TEXT NOT NULL,
    model TEXT NOT NULL,
    profile_json TEXT NOT NULL CHECK(json_valid(profile_json)),
    input_tokens INTEGER NOT NULL CHECK(input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK(output_tokens >= 0),
    assessed_at INTEGER NOT NULL,
    PRIMARY KEY(input_sha256, policy, model)
);

-- The provenance graph (§7, §8): an edge points at a captured version or at
-- a URL nobody captured, never both.
CREATE TABLE source_relations (
    program_id TEXT NOT NULL,
    from_version_id TEXT NOT NULL,
    to_version_id TEXT,
    to_url TEXT,
    kind TEXT NOT NULL CHECK(kind IN (
        'copy_of','contains_copy_of','archive_of','canonical_of','cites','cited_for_claim'
    )),
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json)),
    detected_at INTEGER NOT NULL,
    CHECK((to_version_id IS NULL) <> (to_url IS NULL)),
    FOREIGN KEY(program_id, from_version_id)
        REFERENCES learning_source_versions(program_id, id) ON DELETE CASCADE,
    FOREIGN KEY(program_id, to_version_id)
        REFERENCES learning_source_versions(program_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX source_relations_edge ON source_relations(
    program_id, from_version_id, kind, COALESCE(to_version_id, ''), COALESCE(to_url, '')
);
CREATE INDEX source_relations_target ON source_relations(program_id, to_version_id);

-- The user's overrides, one shape per scope:
--   source        one source in one course: any level, Primary included;
--   site          a registrable domain everywhere: a standing, never a level;
--   site_subject  a registrable domain for one subject class everywhere: any
--                 level, Primary included (Primary stays a relation to a
--                 subject).
CREATE TABLE source_trust_overrides (
    scope TEXT NOT NULL CHECK(scope IN ('source','site','site_subject')),
    program_id TEXT,
    source_id TEXT,
    registrable_domain TEXT,
    -- site_subject: SubjectKey of the class, and the class itself.
    class_key TEXT,
    class_json TEXT CHECK(class_json IS NULL OR json_valid(class_json)),
    level TEXT CHECK(level IS NULL OR level IN (
        'primary','authoritative','established','community','unknown','distrusted'
    )),
    standing TEXT CHECK(standing IS NULL OR standing IN (
        'institutional','identified','community','distrusted'
    )),
    note TEXT,
    set_at INTEGER NOT NULL,
    CHECK(CASE scope
        WHEN 'source' THEN program_id IS NOT NULL AND source_id IS NOT NULL
            AND registrable_domain IS NULL AND class_key IS NULL AND class_json IS NULL
            AND level IS NOT NULL AND standing IS NULL
        WHEN 'site' THEN program_id IS NULL AND source_id IS NULL
            AND registrable_domain IS NOT NULL AND class_key IS NULL AND class_json IS NULL
            AND level IS NULL AND standing IS NOT NULL
        WHEN 'site_subject' THEN program_id IS NULL AND source_id IS NULL
            AND registrable_domain IS NOT NULL AND class_key IS NOT NULL
            AND class_json IS NOT NULL AND json_extract(class_json, '$.key') = class_key
            AND level IS NOT NULL AND standing IS NULL
        ELSE 0
    END),
    -- Primary only for a source, or for a site within a subject class.
    CHECK(level IS NOT 'primary' OR scope IN ('source','site_subject')),
    FOREIGN KEY(program_id, source_id)
        REFERENCES learning_source_library(program_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX source_trust_overrides_source
    ON source_trust_overrides(program_id, source_id) WHERE scope = 'source';
CREATE UNIQUE INDEX source_trust_overrides_site
    ON source_trust_overrides(registrable_domain) WHERE scope = 'site';
CREATE UNIQUE INDEX source_trust_overrides_site_subject
    ON source_trust_overrides(registrable_domain, class_key) WHERE scope = 'site_subject';

-- Labelled outcomes for calibration (§13). Kept when the lesson or claim
-- goes; the course takes them with it. `decision_right` is whether the gate's
-- decision was right.
CREATE TABLE source_trust_outcomes (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    claim_id TEXT NOT NULL,
    source_version_id TEXT NOT NULL,
    origin_key TEXT NOT NULL,
    level TEXT NOT NULL CHECK(level IN (
        'primary','authoritative','established','community','unknown','distrusted'
    )),
    claim_kind TEXT NOT NULL CHECK(claim_kind IN (
        'specification','measurement','version_bound','definition','practice','opinion',
        'historical','general'
    )),
    decision_sufficient INTEGER NOT NULL CHECK(decision_sufficient IN (0,1)),
    decision_right INTEGER NOT NULL CHECK(decision_right IN (0,1)),
    label_source TEXT NOT NULL CHECK(label_source IN (
        'user_accept_source','user_confirm','user_remove','user_edit','verifier_agree',
        'verifier_disagree','contrary_evidence'
    )),
    policy TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX source_trust_outcomes_cell ON source_trust_outcomes(level, claim_kind, at);
CREATE INDEX source_trust_outcomes_origin ON source_trust_outcomes(origin_key, at);

-- migration: 20261018150000_source_trust_outcome_evidence_label
-- Calibration learns from evidence the user attaches: an attach that
-- verifies a claim the gate had weighed is an outcome labelled
-- 'evidence_added' (lattice-core `LabelSource::EvidenceAdded`), so the
-- label vocabulary of source_trust_outcomes gains it. SQLite cannot alter a
-- CHECK, so the table is rebuilt with its rows; no table references it, so
-- the copy, drop and rename lose nothing.
-- Design: docs/design/2026-10-18-source-provenance-and-trust.md §13 and its
-- P5 as-built notes.
CREATE TABLE source_trust_outcomes_next (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    claim_id TEXT NOT NULL,
    source_version_id TEXT NOT NULL,
    origin_key TEXT NOT NULL,
    level TEXT NOT NULL CHECK(level IN (
        'primary','authoritative','established','community','unknown','distrusted'
    )),
    claim_kind TEXT NOT NULL CHECK(claim_kind IN (
        'specification','measurement','version_bound','definition','practice','opinion',
        'historical','general'
    )),
    decision_sufficient INTEGER NOT NULL CHECK(decision_sufficient IN (0,1)),
    decision_right INTEGER NOT NULL CHECK(decision_right IN (0,1)),
    label_source TEXT NOT NULL CHECK(label_source IN (
        'user_accept_source','user_confirm','user_remove','user_edit','verifier_agree',
        'verifier_disagree','contrary_evidence','evidence_added'
    )),
    policy TEXT NOT NULL,
    at INTEGER NOT NULL
);
INSERT INTO source_trust_outcomes_next(
    id, program_id, lesson_id, claim_id, source_version_id, origin_key, level, claim_kind,
    decision_sufficient, decision_right, label_source, policy, at
)
SELECT
    id, program_id, lesson_id, claim_id, source_version_id, origin_key, level, claim_kind,
    decision_sufficient, decision_right, label_source, policy, at
FROM source_trust_outcomes
ORDER BY rowid;
DROP TABLE source_trust_outcomes;
ALTER TABLE source_trust_outcomes_next RENAME TO source_trust_outcomes;
CREATE INDEX source_trust_outcomes_cell ON source_trust_outcomes(level, claim_kind, at);
CREATE INDEX source_trust_outcomes_origin ON source_trust_outcomes(origin_key, at);
CREATE INDEX source_trust_outcomes_claim ON source_trust_outcomes(claim_id, label_source);

-- migration: 20261018180000_sourcing_owner_cache
-- Sourcing owner cache: subject owner origins resolved via Wikidata,
-- registries or code forge (GitHub). Design 2026-10-18 §3.7.
CREATE TABLE IF NOT EXISTS sourcing_owner_cache (
    cache_key TEXT PRIMARY KEY NOT NULL,
    subject_name TEXT NOT NULL,
    subject_kind TEXT NOT NULL,
    origins_json TEXT NOT NULL,
    resolved_by TEXT,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sourcing_owner_cache_updated_at
    ON sourcing_owner_cache(updated_at);

-- migration: 20261020120000_llama_cpp_embeddings
-- Safetensors embedding models cannot be loaded by the llama.cpp runtime: their rows go, their files stay for the user to remove in Settings.
DELETE FROM models WHERE model_type = 'embedding' AND storage_kind = 'local_dir';

-- migration: 20261020130000_drop_sparse_terms
-- Sparse retrieval is removed: no curated model has a sparse head and llama.cpp cannot run one; BM25 (FTS5) stays the lexical branch.
DROP INDEX IF EXISTS idx_chunk_sparse_terms_lookup;
DROP TABLE IF EXISTS chunk_sparse_terms;

-- migration: 20261021120000_lesson_teaching_findings
-- Teaching-review findings the repairs did not settle. The lesson publishes,
-- and each finding waits for the user in the lesson's review panel, with the
-- reviewer's note and the part of the lesson it is about, until the user
-- keeps the text as written.
--
-- A finding is identified by its kind and place (`finding_key`, such as
-- `teaching:section-3`), never by its wording, which the reviewer rewrites
-- every pass. `unit_sha256` binds it to the text of that part: while the text
-- is unchanged the machine does not repair it again, and a "keep as written"
-- stands.
CREATE TABLE learning_lesson_teaching_findings (
  lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE,
  finding_key TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('teaching','answer_key','structure','quotation')),
  site TEXT NOT NULL CHECK(site IN ('lesson','section','question')),
  unit_index INTEGER CHECK((site = 'lesson') = (unit_index IS NULL) AND (unit_index IS NULL OR unit_index >= 0)),
  unit_title TEXT NOT NULL,
  unit_sha256 TEXT NOT NULL,
  note TEXT NOT NULL,
  passage TEXT,
  repairs INTEGER NOT NULL CHECK(repairs >= 0),
  state TEXT NOT NULL CHECK(state IN ('waiting','kept')),
  job_id TEXT,
  found_at INTEGER NOT NULL,
  kept_at INTEGER CHECK((state = 'kept') = (kept_at IS NOT NULL)),
  PRIMARY KEY(lesson_id, finding_key)
);

-- migration: 20261022120000_source_selection_note
-- Why the research planner selected a source: the reason it gave with the
-- selection ("which gap each selection can resolve, including its scope and
-- authority"). The source-standing-v2 judgement reads it as how the course
-- obtained the page, a selection rather than a verdict on standing
-- (docs/design/2026-10-21-claim-official-sources.md §4.4). Existing rows keep
-- NULL: the judgement sees who added them without a note. Nothing converts.
ALTER TABLE learning_source_library ADD COLUMN selection_note TEXT NULL;

-- migration: 20261024120000_quizzes_and_tests
-- Quizzes and tests: the assessment engine becomes the only quiz system
-- (docs/design/2026-10-23-quizzes-and-tests.md, section 6.2).
--
-- CHECK lists and NOT NULL constraints change in place with SQLite's
-- documented procedure for constraint-only changes
-- (lang_altertable.html#otheralter), as 20261016100000 does: sqlx-sqlite runs
-- every migration inside a transaction where PRAGMA foreign_keys=OFF is a
-- no-op, so a copy/drop/rename rebuild would cascade-delete child rows on DROP
-- or fail on RESTRICT. Widening a CHECK list, and removing a CHECK or a NOT
-- NULL, never invalidates a stored row, so no row is copied or moved.

PRAGMA writable_schema = ON;

-- Item formats: multiple_choice is renamed single_choice, and five formats join.
UPDATE sqlite_schema
SET sql = replace(
    sql,
    '''multiple_choice'',''short_answer'',''explanation'',''ordering'',''artifact''',
    '''single_choice'',''multi_select'',''true_false'',''short_answer'',''cloze'',''matching'',''ordering'',''explanation'',''artifact'''
)
WHERE type = 'table' AND name IN (
    'learning_assessment_blueprint_slots',
    'learning_assessment_candidates',
    'learning_assessment_form_items'
);

-- Written answers wait for the grading job as 'pending'.
UPDATE sqlite_schema
SET sql = replace(
    sql,
    '''deterministic'',''provisional'',''uncertain'',''needs_review''',
    '''deterministic'',''provisional'',''uncertain'',''needs_review'',''pending'''
)
WHERE type = 'table' AND name IN (
    'learning_assessment_submissions',
    'learning_assessment_item_results'
);

-- A course exam's derived length may pass eight hours.
UPDATE sqlite_schema
SET sql = replace(
    sql,
    'expected_minutes INTEGER NOT NULL CHECK(expected_minutes BETWEEN 1 AND 480)',
    'expected_minutes INTEGER NOT NULL CHECK(expected_minutes >= 1)'
)
WHERE type = 'table' AND name IN (
    'learning_assessment_blueprints',
    'learning_assessment_forms'
);

-- No verdict while any item is pending: passed is NULL until then.
UPDATE sqlite_schema
SET sql = replace(
    sql,
    'passed INTEGER NOT NULL CHECK(passed IN (0,1))',
    'passed INTEGER CHECK(passed IN (0,1))'
)
WHERE type = 'table' AND name = 'learning_assessment_submissions';

-- The single-index columns below are dropped, and SQLite refuses DROP COLUMN
-- while a table-level CHECK names the column, so that CHECK goes first. The
-- stored CREATE text keeps the line ends of the checkout the app was built
-- from (CRLF on Windows), so the CHECK is removed after either.
UPDATE sqlite_schema
SET sql = replace(
    replace(
        sql,
        ',' || char(13) || char(10) || '    CHECK(selected_index IS NULL OR selected_index >= 0)',
        ''
    ),
    ',' || char(10) || '    CHECK(selected_index IS NULL OR selected_index >= 0)',
    ''
)
WHERE type = 'table' AND name IN (
    'learning_assessment_answer_keys',
    'learning_assessment_response_revisions'
);

-- RESET turns writable_schema off and reparses the edited schema; a syntax
-- error fails the migration here and the transaction rolls the edit back.
PRAGMA writable_schema = RESET;

-- Each renamed row is checked against the new list as it is written.
UPDATE learning_assessment_candidates SET format = 'single_choice' WHERE format = 'multiple_choice';
UPDATE learning_assessment_form_items SET format = 'single_choice' WHERE format = 'multiple_choice';
UPDATE learning_assessment_blueprint_slots SET format = 'single_choice' WHERE format = 'multiple_choice';

-- Which quiz a blueprint is: the lesson, module or course it covers (NULL id
-- for the course). Purposes keep their meaning: checkpoint is a lesson quiz,
-- module_test a module test, cumulative the course exam.
ALTER TABLE learning_assessment_blueprints
    ADD COLUMN scope_kind TEXT CHECK(scope_kind IN ('lesson','module','course'));
ALTER TABLE learning_assessment_blueprints ADD COLUMN scope_id TEXT;
CREATE INDEX learning_assessment_blueprints_scope
    ON learning_assessment_blueprints(program_id, scope_kind, scope_id, status, revision DESC);

-- Blueprints written before scopes existed: module tests take the module of
-- their first slot's outcome, a cumulative blueprint covers the course, and a
-- checkpoint whose first outcome belongs to a lesson is that lesson's quiz.
UPDATE learning_assessment_blueprints
SET scope_kind = 'module',
    scope_id = (
        SELECT o.module_id
        FROM learning_assessment_blueprint_slots s
        JOIN learning_outcome_definitions o ON o.id = s.outcome_id
        WHERE s.blueprint_id = learning_assessment_blueprints.id
          AND s.blueprint_revision = learning_assessment_blueprints.revision
        ORDER BY s.ordinal LIMIT 1
    )
WHERE scope_kind IS NULL AND purpose = 'module_test';
UPDATE learning_assessment_blueprints
SET scope_kind = 'course', scope_id = NULL
WHERE scope_kind IS NULL AND purpose = 'cumulative';
UPDATE learning_assessment_blueprints
SET scope_kind = 'lesson',
    scope_id = (
        SELECT o.lesson_id
        FROM learning_assessment_blueprint_slots s
        JOIN learning_outcome_definitions o ON o.id = s.outcome_id
        WHERE s.blueprint_id = learning_assessment_blueprints.id
          AND s.blueprint_revision = learning_assessment_blueprints.revision
        ORDER BY s.ordinal LIMIT 1
    )
WHERE scope_kind IS NULL AND purpose = 'checkpoint';
-- A blueprint whose scope could not be resolved stays unscoped and is never
-- offered as a quiz; its forms keep their history.
UPDATE learning_assessment_blueprints
SET scope_kind = NULL
WHERE scope_kind IN ('module','lesson') AND scope_id IS NULL;

-- One tagged key per candidate (LearningAssessmentKey, internal, never over
-- IPC), chosen by the candidate's format; the three typed columns go.
ALTER TABLE learning_assessment_answer_keys ADD COLUMN key_json TEXT NOT NULL DEFAULT '{}';
UPDATE learning_assessment_answer_keys
SET key_json = (
    SELECT CASE c.format
        WHEN 'single_choice' THEN json_object('kind','choice','value',learning_assessment_answer_keys.selected_index)
        WHEN 'ordering' THEN json_object('kind','ordering','value',json(learning_assessment_answer_keys.ordered_values_json))
        WHEN 'short_answer' THEN json_object('kind','text','value',json_object(
            'variants',json(learning_assessment_answer_keys.accepted_answers_json),'numeric',NULL))
        ELSE json_object('kind','rubric')
    END
    FROM learning_assessment_candidates c
    WHERE c.id = learning_assessment_answer_keys.candidate_id
);
ALTER TABLE learning_assessment_answer_keys DROP COLUMN selected_index;
ALTER TABLE learning_assessment_answer_keys DROP COLUMN accepted_answers_json;
ALTER TABLE learning_assessment_answer_keys DROP COLUMN ordered_values_json;
-- Per option, why it is wrong (single choice and multi-select); '[]' otherwise.
ALTER TABLE learning_assessment_answer_keys
    ADD COLUMN distractor_rationales_json TEXT NOT NULL DEFAULT '[]';

-- The bank: blinded key review status, where an item came from, and the
-- lesson it was written for (NULL for module and course items).
ALTER TABLE learning_assessment_candidates
    ADD COLUMN review_status TEXT NOT NULL DEFAULT 'agreed'
    CHECK(review_status IN ('agreed','disputed','dropped','reported'));
ALTER TABLE learning_assessment_candidates
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'bank'
    CHECK(origin IN ('lesson','bank','migrated'));
ALTER TABLE learning_assessment_candidates ADD COLUMN lesson_id TEXT;
-- The passage the item was written from (verbatim in its lesson block or
-- source), shown as the source line and given to the grader as reference.
ALTER TABLE learning_assessment_candidates ADD COLUMN source_quote TEXT NOT NULL DEFAULT '';
-- Matching's left-hand entries; options_json holds the right-hand side.
ALTER TABLE learning_assessment_candidates ADD COLUMN left_items_json TEXT NOT NULL DEFAULT '[]';
CREATE INDEX learning_assessment_candidates_lesson
    ON learning_assessment_candidates(program_id, lesson_id, review_status);

-- Shuffled option order per form item: shown position -> authored index.
ALTER TABLE learning_assessment_form_items
    ADD COLUMN option_order_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE learning_assessment_form_items
    ADD COLUMN left_items_json TEXT NOT NULL DEFAULT '[]';

-- Forms draw from the course's whole bank by requirement (outcome, format,
-- difficulty), so blueprints no longer own a candidate list.
DROP TABLE learning_assessment_blueprint_candidates;

-- A form is graded or practice, and remembers the quiz it was taken for.
ALTER TABLE learning_assessment_forms
    ADD COLUMN mode TEXT NOT NULL DEFAULT 'graded' CHECK(mode IN ('graded','practice'));
ALTER TABLE learning_assessment_forms
    ADD COLUMN scope_kind TEXT CHECK(scope_kind IN ('lesson','module','course'));
ALTER TABLE learning_assessment_forms ADD COLUMN scope_id TEXT;
UPDATE learning_assessment_forms
SET scope_kind = (
        SELECT b.scope_kind FROM learning_assessment_blueprints b
        WHERE b.id = learning_assessment_forms.blueprint_id
          AND b.revision = learning_assessment_forms.blueprint_revision
    ),
    scope_id = (
        SELECT b.scope_id FROM learning_assessment_blueprints b
        WHERE b.id = learning_assessment_forms.blueprint_id
          AND b.revision = learning_assessment_forms.blueprint_revision
    );
CREATE INDEX learning_assessment_forms_scope
    ON learning_assessment_forms(program_id, scope_kind, scope_id, created_at DESC);

-- Responses for every format: chosen indices (single choice, true/false,
-- multi-select), one text per cloze blank, and a right-hand index (or null)
-- per matching pair. A single choice is a one-element selected_indices.
ALTER TABLE learning_assessment_response_revisions
    ADD COLUMN selected_indices_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE learning_assessment_response_revisions
    ADD COLUMN blank_responses_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE learning_assessment_response_revisions
    ADD COLUMN matches_json TEXT NOT NULL DEFAULT '[]';
UPDATE learning_assessment_response_revisions
SET selected_indices_json = json_array(selected_index)
WHERE selected_index IS NOT NULL;
ALTER TABLE learning_assessment_response_revisions DROP COLUMN selected_index;

-- Overrides and the two-phase submit.
ALTER TABLE learning_assessment_submissions ADD COLUMN score_without_overrides REAL
    CHECK(score_without_overrides IS NULL OR (score_without_overrides >= 0 AND score_without_overrides <= 1));
ALTER TABLE learning_assessment_submissions
    ADD COLUMN pending_items INTEGER NOT NULL DEFAULT 0 CHECK(pending_items >= 0);

-- Partial credit, the per-item why, overrides, and (section 4.3a) the
-- validated grade rationale: summary, per-criterion verdict, what was missing,
-- the learner's own words, what full credit includes, the source quote, and
-- the grader's identity. '{}' for keyed items, whose why is the key reveal
-- plus detail. The rationale replaces the criterion results and artifact
-- quotes, so there is one shape, not two.
ALTER TABLE learning_assessment_item_results ADD COLUMN points_earned REAL NOT NULL DEFAULT 0
    CHECK(points_earned >= 0);
ALTER TABLE learning_assessment_item_results ADD COLUMN points_possible REAL NOT NULL DEFAULT 1
    CHECK(points_possible > 0);
ALTER TABLE learning_assessment_item_results ADD COLUMN detail TEXT NOT NULL DEFAULT '';
ALTER TABLE learning_assessment_item_results
    ADD COLUMN learner_override INTEGER NOT NULL DEFAULT 0 CHECK(learner_override IN (0,1));
ALTER TABLE learning_assessment_item_results
    ADD COLUMN rationale_json TEXT NOT NULL DEFAULT '{}';
UPDATE learning_assessment_item_results
SET points_possible = (
        SELECT fi.points FROM learning_assessment_form_items fi
        WHERE fi.form_id = learning_assessment_item_results.form_id
          AND fi.ordinal = learning_assessment_item_results.item_ordinal
    ),
    points_earned = score * (
        SELECT fi.points FROM learning_assessment_form_items fi
        WHERE fi.form_id = learning_assessment_item_results.form_id
          AND fi.ordinal = learning_assessment_item_results.item_ordinal
    );
ALTER TABLE learning_assessment_item_results DROP COLUMN criterion_results_json;
ALTER TABLE learning_assessment_item_results DROP COLUMN artifact_quotes_json;

-- "I think I was right": one contest per item. The first grade's results and
-- rationale are copied in before the blind regrade, which writes its own
-- results, rationale and its answer to the learner's note.
CREATE TABLE learning_assessment_grade_contests (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    form_id TEXT NOT NULL,
    item_ordinal INTEGER NOT NULL,
    note TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('open','revised','upheld','overridden','failed')),
    first_score REAL NOT NULL CHECK(first_score >= 0 AND first_score <= 1),
    first_results_json TEXT NOT NULL,
    regrade_score REAL CHECK(regrade_score IS NULL OR (regrade_score >= 0 AND regrade_score <= 1)),
    regrade_results_json TEXT,
    regrade_model TEXT,
    regrade_reason TEXT,
    response_to_note TEXT,
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    UNIQUE(form_id, item_ordinal),
    FOREIGN KEY(form_id, item_ordinal)
        REFERENCES learning_assessment_form_items(form_id, ordinal) ON DELETE CASCADE
);
CREATE INDEX learning_assessment_grade_contests_program
    ON learning_assessment_grade_contests(program_id, created_at);

-- "Report this question" on a keyed item: excluded from future forms.
CREATE TABLE learning_assessment_item_reports (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    candidate_id TEXT NOT NULL REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    form_id TEXT REFERENCES learning_assessment_forms(id) ON DELETE SET NULL,
    note TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX learning_assessment_item_reports_program
    ON learning_assessment_item_reports(program_id, candidate_id);

-- Per-course pass marks and the written-answers switch, created lazily.
CREATE TABLE learning_quiz_settings (
    program_id TEXT PRIMARY KEY REFERENCES learning_programs(id) ON DELETE CASCADE,
    quiz_pass REAL NOT NULL DEFAULT 0.7 CHECK(quiz_pass > 0 AND quiz_pass <= 1),
    test_pass REAL NOT NULL DEFAULT 0.75 CHECK(test_pass > 0 AND test_pass <= 1),
    exam_pass REAL NOT NULL DEFAULT 0.75 CHECK(exam_pass > 0 AND exam_pass <= 1),
    written_answers INTEGER NOT NULL DEFAULT 1 CHECK(written_answers IN (0,1)),
    updated_at INTEGER NOT NULL
);

-- Lesson-level outcomes for every prepared lesson. They name their lesson and
-- no module (the lesson row says where it sits), so a lesson moved between
-- modules keeps its outcome, and module outcome lists stay the module's own.
INSERT INTO learning_outcome_definitions(
    id, program_id, module_id, lesson_id, title, description, ordinal, created_at
)
SELECT
    lower(hex(randomblob(4))) || '-' || lower(hex(randomblob(2))) || '-4'
        || substr(lower(hex(randomblob(2))), 2) || '-a'
        || substr(lower(hex(randomblob(2))), 2) || '-' || lower(hex(randomblob(6))),
    l.program_id, NULL, l.id, l.title, l.objective, 100 + l.ordinal,
    CAST(strftime('%s','now') AS INTEGER) * 1000
FROM learning_lessons l
WHERE l.preparation = 'ready'
  AND NOT EXISTS (SELECT 1 FROM learning_outcome_definitions o WHERE o.lesson_id = l.id);

-- Prepared lessons' reviewed questions join their lesson's bank as single
-- choice items (difficulty by former kind: practice 2, quiz 3, test 4).
-- content_sha256 is a uniqueness token for these rows, not a hash.
INSERT INTO learning_assessment_candidates(
    id, program_id, outcome_id, format, difficulty, prompt, options_json, artifact_kind,
    rubric_json, source_version_ids_json, authored_by, author_model, content_sha256,
    created_at, review_status, origin, lesson_id
)
SELECT
    q.id, l.program_id, o.id, 'single_choice',
    CASE q.kind WHEN 'practice' THEN 2 WHEN 'quiz' THEN 3 ELSE 4 END,
    q.prompt, q.options_json, NULL, '[]', q.source_ids_json, 'model', NULL,
    'migrated:' || q.id, CAST(strftime('%s','now') AS INTEGER) * 1000,
    'agreed', 'migrated', l.id
FROM learning_questions q
JOIN learning_lessons l ON l.id = q.lesson_id
JOIN learning_outcome_definitions o ON o.lesson_id = l.id
JOIN learning_answer_keys k ON k.question_id = q.id;
INSERT INTO learning_assessment_candidate_outcomes(candidate_id, outcome_id)
SELECT c.id, c.outcome_id FROM learning_assessment_candidates c WHERE c.origin = 'migrated';
INSERT INTO learning_assessment_answer_keys(candidate_id, explanation, key_json)
SELECT k.question_id, k.explanation, json_object('kind','choice','value',k.correct_index)
FROM learning_answer_keys k
JOIN learning_assessment_candidates c ON c.id = k.question_id AND c.origin = 'migrated';

-- Quick checks end. Attempt history is not carried (owner decision 5). The
-- answer keys go before the questions so their content triggers never fire
-- against a missing table; each table's triggers and indexes go with it.
DROP TABLE learning_attempts;
DROP TABLE learning_answer_keys;
DROP TABLE learning_questions;

-- Fail (and roll back) unless every edit is in force and nothing new can
-- block a course delete. The CREATE/DROP of a main-schema table also bumps
-- the schema cookie so pooled connections reload the edited schema.
CREATE TABLE _lattice_quizzes_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _lattice_quizzes_guard (ok)
SELECT
    (SELECT count(*) FROM sqlite_schema
     WHERE type = 'table'
       AND name IN ('learning_assessment_blueprint_slots','learning_assessment_candidates','learning_assessment_form_items')
       AND sql LIKE '%''single_choice'',''multi_select'',''true_false'',''short_answer'',''cloze'',''matching'',''ordering'',''explanation'',''artifact''%'
       AND sql NOT LIKE '%multiple_choice%') = 3
  AND (SELECT count(*) FROM sqlite_schema
       WHERE type = 'table'
         AND name IN ('learning_assessment_submissions','learning_assessment_item_results')
         AND sql LIKE '%''needs_review'',''pending''%') = 2
  AND (SELECT count(*) FROM sqlite_schema
       WHERE type = 'table'
         AND name IN ('learning_assessment_blueprints','learning_assessment_forms')
         AND sql LIKE '%CHECK(expected_minutes >= 1)%') = 2
  AND (SELECT "notnull" FROM pragma_table_info('learning_assessment_submissions') WHERE name = 'passed') = 0
  AND (SELECT count(*) FROM pragma_table_info('learning_assessment_answer_keys')
       WHERE name IN ('selected_index','accepted_answers_json','ordered_values_json')) = 0
  AND (SELECT count(*) FROM pragma_table_info('learning_assessment_response_revisions') WHERE name = 'selected_index') = 0
  AND (SELECT count(*) FROM pragma_table_info('learning_assessment_item_results')
       WHERE name IN ('criterion_results_json','artifact_quotes_json')) = 0
  AND (SELECT count(*) FROM sqlite_schema
       WHERE type = 'table' AND name IN ('learning_questions','learning_answer_keys','learning_attempts',
                                         'learning_assessment_blueprint_candidates')) = 0
  AND (SELECT count(DISTINCT id) FROM pragma_foreign_key_list('learning_assessment_grade_contests') WHERE on_delete = 'CASCADE') = 2
  AND (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_grade_contests') WHERE on_delete NOT IN ('CASCADE','SET NULL')) = 0
  AND (SELECT count(*) FROM pragma_foreign_key_list('learning_assessment_item_reports') WHERE on_delete NOT IN ('CASCADE','SET NULL')) = 0
  AND (SELECT count(*) FROM pragma_foreign_key_list('learning_quiz_settings') WHERE on_delete <> 'CASCADE') = 0
  AND (SELECT count(*) FROM learning_assessment_answer_keys WHERE key_json = '{}') = 0;
DROP TABLE _lattice_quizzes_guard;

-- migration: 20261024130000_document_path_prefix_index
-- The UNIQUE file_path constraint already supplies the binary equality index.
-- Use the redundant named index for ASCII case-insensitive directory ranges,
-- matching SQLite LIKE's existing path semantics without a scan per folder.
DROP INDEX IF EXISTS idx_documents_file_path;
CREATE INDEX idx_documents_file_path ON documents(file_path COLLATE NOCASE);

-- migration: 20261025120000_fts_rowid_maintenance
-- FTS5 does not index UNINDEXED columns. Keep durable, indexed identities in
-- ordinary tables and address FTS entries by their INTEGER rowid.

CREATE TABLE chunk_fts_rowids (
    fts_rowid INTEGER PRIMARY KEY,
    chunk_id TEXT NOT NULL UNIQUE
);

INSERT INTO chunk_fts_rowids(chunk_id) SELECT id FROM text_chunks;

DROP TRIGGER IF EXISTS chunks_fts_insert;
DROP TRIGGER IF EXISTS chunks_fts_update;
DROP TRIGGER IF EXISTS chunks_fts_delete;
DELETE FROM chunks_fts;
DELETE FROM chunks_trigram;
INSERT INTO chunks_fts(rowid, chunk_id, content, header)
SELECT m.fts_rowid, c.id, c.content, c.context_prefix
FROM text_chunks c JOIN chunk_fts_rowids m ON m.chunk_id=c.id;
INSERT INTO chunks_trigram(rowid, chunk_id, content, header)
SELECT m.fts_rowid, c.id, c.content, c.context_prefix
FROM text_chunks c JOIN chunk_fts_rowids m ON m.chunk_id=c.id;

CREATE TRIGGER chunks_fts_insert AFTER INSERT ON text_chunks BEGIN
  INSERT INTO chunk_fts_rowids(chunk_id) VALUES(new.id);
  INSERT INTO chunks_fts(rowid,chunk_id,content,header)
    SELECT fts_rowid,new.id,new.content,new.context_prefix FROM chunk_fts_rowids WHERE chunk_id=new.id;
  INSERT INTO chunks_trigram(rowid,chunk_id,content,header)
    SELECT fts_rowid,new.id,new.content,new.context_prefix FROM chunk_fts_rowids WHERE chunk_id=new.id;
END;

CREATE TRIGGER chunks_fts_update AFTER UPDATE OF id,content,context_prefix ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid=(SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id=old.id);
  DELETE FROM chunks_trigram WHERE rowid=(SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id=old.id);
  UPDATE chunk_fts_rowids SET chunk_id=new.id WHERE chunk_id=old.id;
  INSERT INTO chunks_fts(rowid,chunk_id,content,header)
    SELECT fts_rowid,new.id,new.content,new.context_prefix FROM chunk_fts_rowids WHERE chunk_id=new.id;
  INSERT INTO chunks_trigram(rowid,chunk_id,content,header)
    SELECT fts_rowid,new.id,new.content,new.context_prefix FROM chunk_fts_rowids WHERE chunk_id=new.id;
END;

CREATE TRIGGER chunks_fts_delete AFTER DELETE ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid=(SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id=old.id);
  DELETE FROM chunks_trigram WHERE rowid=(SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id=old.id);
  DELETE FROM chunk_fts_rowids WHERE chunk_id=old.id;
END;

-- Source primary keys are unique within each source kind. Keep the identity
-- normalized so trigger lookups use a compact indexed pair. This intentionally
-- has no FK: AFTER DELETE triggers must still find the rowid after cascades.
CREATE TABLE conversation_search_fts_rowids (
    fts_rowid INTEGER PRIMARY KEY,
    source TEXT NOT NULL CHECK(source IN ('title','message','bookmark')),
    source_id TEXT NOT NULL,
    UNIQUE(source, source_id)
);

DROP TRIGGER IF EXISTS trg_conversation_search_fts_conversation_ai;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_conversation_au;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_conversation_ad;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_message_ai;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_message_au;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_message_ad;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_bookmark_ai;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_bookmark_au;
DROP TRIGGER IF EXISTS trg_conversation_search_fts_bookmark_ad;

DELETE FROM conversation_search_fts;
INSERT INTO conversation_search_fts_rowids(source,source_id)
 SELECT 'title',id FROM conversations;
INSERT INTO conversation_search_fts_rowids(source,source_id)
 SELECT 'message',id FROM conversation_messages;
INSERT INTO conversation_search_fts_rowids(source,source_id)
 SELECT 'bookmark',id FROM conversation_message_bookmarks;
INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT r.fts_rowid,c.id,NULL,'title',COALESCE(c.title,'') FROM conversations c
 JOIN conversation_search_fts_rowids r ON r.source='title' AND r.source_id=c.id;
INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT r.fts_rowid,m.conversation_id,m.id,'message',COALESCE(m.content,'') FROM conversation_messages m
 JOIN conversation_search_fts_rowids r ON r.source='message' AND r.source_id=m.id;
INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT r.fts_rowid,b.conversation_id,b.message_id,'bookmark',TRIM(COALESCE(b.title,'')||' '||COALESCE(b.note,'')) FROM conversation_message_bookmarks b
 JOIN conversation_search_fts_rowids r ON r.source='bookmark' AND r.source_id=b.id;

CREATE TRIGGER trg_conversation_search_fts_conversation_ai AFTER INSERT ON conversations BEGIN
 INSERT INTO conversation_search_fts_rowids(source,source_id) VALUES('title',new.id);
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.id,NULL,'title',COALESCE(new.title,'') FROM conversation_search_fts_rowids WHERE source='title' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_conversation_au AFTER UPDATE OF title,id ON conversations BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='title' AND source_id=old.id);
 UPDATE conversation_search_fts_rowids SET source_id=new.id WHERE source='title' AND source_id=old.id;
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.id,NULL,'title',COALESCE(new.title,'') FROM conversation_search_fts_rowids WHERE source='title' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_conversation_ad AFTER DELETE ON conversations BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='title' AND source_id=old.id);
 DELETE FROM conversation_search_fts_rowids WHERE source='title' AND source_id=old.id;
END;
CREATE TRIGGER trg_conversation_search_fts_message_ai AFTER INSERT ON conversation_messages BEGIN
 INSERT INTO conversation_search_fts_rowids(source,source_id) VALUES('message',new.id);
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.conversation_id,new.id,'message',COALESCE(new.content,'') FROM conversation_search_fts_rowids WHERE source='message' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_message_au AFTER UPDATE OF content,id,conversation_id ON conversation_messages BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='message' AND source_id=old.id);
 UPDATE conversation_search_fts_rowids SET source_id=new.id WHERE source='message' AND source_id=old.id;
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.conversation_id,new.id,'message',COALESCE(new.content,'') FROM conversation_search_fts_rowids WHERE source='message' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_message_ad AFTER DELETE ON conversation_messages BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='message' AND source_id=old.id);
 DELETE FROM conversation_search_fts_rowids WHERE source='message' AND source_id=old.id;
END;
CREATE TRIGGER trg_conversation_search_fts_bookmark_ai AFTER INSERT ON conversation_message_bookmarks BEGIN
 INSERT INTO conversation_search_fts_rowids(source,source_id) VALUES('bookmark',new.id);
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.conversation_id,new.message_id,'bookmark',TRIM(COALESCE(new.title,'')||' '||COALESCE(new.note,'')) FROM conversation_search_fts_rowids WHERE source='bookmark' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_bookmark_au AFTER UPDATE OF id,title,note,conversation_id,message_id ON conversation_message_bookmarks BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='bookmark' AND source_id=old.id);
 UPDATE conversation_search_fts_rowids SET source_id=new.id WHERE source='bookmark' AND source_id=old.id;
 INSERT INTO conversation_search_fts(rowid,conversation_id,message_id,source,content)
 SELECT fts_rowid,new.conversation_id,new.message_id,'bookmark',TRIM(COALESCE(new.title,'')||' '||COALESCE(new.note,'')) FROM conversation_search_fts_rowids WHERE source='bookmark' AND source_id=new.id;
END;
CREATE TRIGGER trg_conversation_search_fts_bookmark_ad AFTER DELETE ON conversation_message_bookmarks BEGIN
 DELETE FROM conversation_search_fts WHERE rowid=(SELECT fts_rowid FROM conversation_search_fts_rowids WHERE source='bookmark' AND source_id=old.id);
 DELETE FROM conversation_search_fts_rowids WHERE source='bookmark' AND source_id=old.id;
END;

-- migration: 20261025121000_persistence_invariants
-- Remove standalone indexes that duplicate a UNIQUE/PRIMARY KEY index.
-- These names are not referenced by INDEXED BY anywhere in the application.
DROP INDEX IF EXISTS idx_conversation_summaries_conversation_id;
DROP INDEX IF EXISTS idx_document_space_memberships_document_space;
DROP INDEX IF EXISTS idx_document_tags_composite;
DROP INDEX IF EXISTS idx_favorites_document_id;
DROP INDEX IF EXISTS idx_mentions_name;
DROP INDEX IF EXISTS idx_models_model_id;
DROP INDEX IF EXISTS idx_recent_documents_document_id;
DROP INDEX IF EXISTS idx_tags_name;
DROP INDEX IF EXISTS idx_watch_folders_path;

-- Child-side indexes support FK cascade work and embedding-generation cleanup.
CREATE INDEX IF NOT EXISTS idx_embedding_generation_vectors_chunk_id
    ON embedding_generation_vectors(chunk_id);
CREATE INDEX IF NOT EXISTS idx_image_metadata_document_id
    ON image_metadata(document_id);
CREATE INDEX IF NOT EXISTS idx_conversation_summaries_up_to_message_id
    ON conversation_summaries(up_to_message_id);

-- Fail the upgrade with a visible CHECK failure if existing data violates the
-- new document rules. This is a read-only validation; it never repairs rows.
CREATE TEMP TABLE persistence_invariant_validation (
    violation_count INTEGER NOT NULL
        CONSTRAINT documents_id_size_status_invariant CHECK (violation_count = 0)
);
INSERT INTO persistence_invariant_validation
SELECT COUNT(*) FROM documents
WHERE id IS NULL OR size_bytes < 0
   OR typeof(size_bytes) <> 'integer'
   OR status NOT IN ('pending', 'processing', 'indexed', 'failed');
DROP TABLE persistence_invariant_validation;

-- SQLite TEXT PRIMARY KEY historically permits NULL unless explicitly NOT NULL.
-- These guards make new and modified documents conform to the Rust domain model
-- without rebuilding documents (which is referenced by many cascading FKs).
-- Existing rows are intentionally left untouched; no data is silently rewritten.
CREATE TRIGGER IF NOT EXISTS documents_invariants_before_insert
BEFORE INSERT ON documents
WHEN NEW.id IS NULL
  OR NEW.size_bytes < 0
  OR typeof(NEW.size_bytes) <> 'integer'
  OR NEW.status NOT IN ('pending', 'processing', 'indexed', 'failed')
BEGIN
    SELECT RAISE(ABORT, 'documents invariant: id required, size_bytes nonnegative, and status valid');
END;

CREATE TRIGGER IF NOT EXISTS documents_invariants_before_update
BEFORE UPDATE OF id, size_bytes, status ON documents
WHEN NEW.id IS NULL
  OR NEW.size_bytes < 0
  OR typeof(NEW.size_bytes) <> 'integer'
  OR NEW.status NOT IN ('pending', 'processing', 'indexed', 'failed')
BEGIN
    SELECT RAISE(ABORT, 'documents invariant: id required, size_bytes nonnegative, and status valid');
END;

-- migration: 20261025122000_document_error_message
-- Preserve the diagnostic attached to a failed document across repository
-- reads and aggregate saves.
ALTER TABLE documents ADD COLUMN error_message TEXT;

-- migration: 20261026090000_study_deck_targets
-- When a deck's cards must be remembered by, such as an interview. Reviews
-- before then are spaced to fit the time left. The date is the learner's own,
-- so it sits beside the deck rather than on it and never travels in a pack.
CREATE TABLE study_deck_targets (
    deck_id TEXT PRIMARY KEY REFERENCES study_decks(id) ON DELETE CASCADE,
    target_at INTEGER NOT NULL
) STRICT;

-- migration: 20261101120000_tutor_chats
-- A tutor chat is a conversation bound to a course and, when opened from a
-- lesson, to that lesson. Deleting a course leaves its chats as ordinary chats.
-- The Tutor tab lists a course's chats, so the lookup is indexed.
ALTER TABLE conversations ADD COLUMN program_id TEXT
    REFERENCES learning_programs(id) ON DELETE SET NULL;
ALTER TABLE conversations ADD COLUMN lesson_id TEXT
    REFERENCES learning_lessons(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_conversations_program
    ON conversations(program_id, updated_at DESC)
    WHERE program_id IS NOT NULL;

-- migration: 20261101130000_memory_pools
-- A chat shares memory with the chats in its pool: its space, project folder or
-- course (docs/design/2026-10-28-tutor.md §3.4). The sharing the user chose is
-- now named by kind and key, so a new kind of chat needs no migration.
--
-- scope_kind NULL means the user has not decided, and the item follows the rule
-- for its kind. Existing rows keep what they said, 'conversation' included: an
-- upgrade shares nothing the user kept to one chat.
--
-- SQLite cannot alter a check, so the table is rebuilt. The triggers naming it
-- are dropped first, because renaming the new table rechecks every trigger.
DROP TRIGGER trg_memory_scope_superseded;
DROP TRIGGER trg_memory_suppression_evidence;
DROP TRIGGER trg_conversation_memory_invalidate_bd;
DROP INDEX idx_memory_attributes_space;
DROP INDEX idx_memory_attributes_scope;

CREATE TABLE conversation_memory_attributes_new (
    item_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    scope_kind TEXT CHECK(scope_kind IN ('conversation','space','folder','course','personal')),
    scope_key TEXT,
    valid_from TEXT,
    valid_until TEXT,
    verified_at TEXT,
    forgotten INTEGER NOT NULL DEFAULT 0 CHECK(forgotten IN (0,1)),
    CHECK ((COALESCE(scope_kind,'') IN ('space','folder','course')) = (scope_key IS NOT NULL)),
    CHECK (valid_from IS NULL OR valid_until IS NULL OR valid_from < valid_until)
);
INSERT INTO conversation_memory_attributes_new
    (item_id,scope_kind,scope_key,valid_from,valid_until,verified_at,forgotten)
SELECT item_id,scope,space_id,valid_from,valid_until,verified_at,forgotten
FROM conversation_memory_attributes;
DROP TABLE conversation_memory_attributes;
ALTER TABLE conversation_memory_attributes_new RENAME TO conversation_memory_attributes;

CREATE INDEX idx_memory_attributes_scope
    ON conversation_memory_attributes(scope_kind, scope_key, forgotten);

-- A deleted space or course takes the sharing with it. The row stays: it holds
-- the item's dates and says the user wrote or changed the item.
CREATE TRIGGER trg_memory_scope_space_deleted AFTER DELETE ON conversation_spaces
BEGIN
    UPDATE conversation_memory_attributes SET scope_kind=NULL,scope_key=NULL
    WHERE scope_kind='space' AND scope_key=OLD.id;
END;

CREATE TRIGGER trg_memory_scope_course_deleted AFTER DELETE ON learning_programs
BEGIN
    UPDATE conversation_memory_attributes SET scope_kind=NULL,scope_key=NULL
    WHERE scope_kind='course' AND scope_key=OLD.id;
END;

CREATE TRIGGER trg_memory_scope_superseded AFTER UPDATE OF superseded_by ON conversation_memory_items
WHEN NEW.superseded_by IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO conversation_memory_attributes(item_id,scope_kind,scope_key,forgotten)
    SELECT NEW.superseded_by,scope_kind,scope_key,forgotten FROM conversation_memory_attributes WHERE item_id=NEW.id;
END;

CREATE TRIGGER trg_memory_suppression_evidence AFTER INSERT ON conversation_memory_evidence
WHEN NEW.purpose='assertion' AND EXISTS (
    SELECT 1 FROM conversation_memory_suppressions s WHERE s.message_id=NEW.message_id
      AND s.content_digest=NEW.content_digest AND s.start_byte<NEW.end_byte AND s.end_byte>NEW.start_byte
)
BEGIN
    INSERT INTO conversation_memory_attributes(item_id,scope_kind,forgotten) VALUES (NEW.item_id,'conversation',1)
    ON CONFLICT(item_id) DO UPDATE SET forgotten=1,scope_kind='conversation',scope_key=NULL;
    UPDATE conversation_memory_items SET state='resolved' WHERE id=NEW.item_id;
END;

CREATE TRIGGER trg_conversation_memory_invalidate_bd
BEFORE DELETE ON conversation_messages
WHEN EXISTS (SELECT 1 FROM conversations WHERE id = OLD.conversation_id)
 AND EXISTS (
    SELECT 1 FROM conversation_memory_evidence e
    WHERE e.message_id = OLD.id
      AND NOT EXISTS (
          SELECT 1 FROM conversation_memory_attributes a WHERE a.item_id = e.item_id)
 )
BEGIN
    DELETE FROM conversation_memory_items
    WHERE conversation_id = OLD.conversation_id
      AND NOT EXISTS (
          SELECT 1 FROM conversation_memory_attributes a
          WHERE a.item_id = conversation_memory_items.id);
    -- The user's own actions stay on record; they describe items that remain.
    DELETE FROM conversation_memory_events
    WHERE conversation_id = OLD.conversation_id AND operation NOT LIKE 'user\_%' ESCAPE '\';
    DELETE FROM conversation_summaries WHERE conversation_id = OLD.conversation_id;
    INSERT INTO conversation_memory_state (
        conversation_id, schema_version, memory_revision,
        source_transcript_revision, processed_through_sequence,
        validity, last_error_code, updated_at)
    VALUES (OLD.conversation_id, 1, 1, 0, 0, 'rebuild_required',
            'source_deleted', CURRENT_TIMESTAMP)
    ON CONFLICT(conversation_id) DO UPDATE SET
        memory_revision = memory_revision + 1,
        processed_through_sequence = 0,
        source_transcript_revision = 0,
        validity = 'rebuild_required',
        last_error_code = 'source_deleted',
        updated_at = CURRENT_TIMESTAMP;
END;

-- migration: 20261101140000_library_owner
-- Which database owns the files under the lattice home. The startup sweeps
-- delete files no row here names, so a database that did not import them must
-- not run them: a fresh one made when a corrupt database was moved aside, or
-- the one of a second copy of the app. The same id is kept in
-- `<lattice home>/owner`, and the sweeps run only where the two agree. One row,
-- written by the app when this database first takes the files.
CREATE TABLE library_owner (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    owner_id TEXT NOT NULL
) STRICT;

-- migration: 20261102090000_source_admission
-- The admission gate's verdict on a saved page (claim classes design 3.5(4)):
-- the reason it is not a source, and the gate version that read it. A page the
-- gate refused stays in the library, for the user to delete, but leaves
-- retrieval and citation: nothing is compared with it again.
ALTER TABLE learning_source_versions ADD COLUMN not_a_source TEXT NULL;
ALTER TABLE learning_source_versions ADD COLUMN admission_policy TEXT NULL;

-- migration: 20261102100000_clean_slate
-- The clean slate (claim classes design 3.9). Lesson preparation starts again
-- under the new pipeline: no old work resumes, and none of the old pipeline's
-- unpublished state is read. Programs, modules, lessons and outlines, the
-- source library and its provenance, the labelled examples of the checker,
-- and everything of a lesson that is ready are kept.

-- Unfinished preparation (pending, running, or waiting to retry) ends, with
-- the checkpoints it would have resumed from.
DELETE FROM job_checkpoints
 WHERE job_id IN (SELECT id FROM jobs
                   WHERE kind = 'learning.lesson_preparation'
                     AND status IN ('pending', 'running'));

UPDATE jobs
   SET status = 'cancelled',
       finished_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER),
       retry_not_before = NULL,
       result_ref = NULL,
       error_code = NULL,
       error_message = NULL,
       progress_message = 'Preparation starts again under the new pipeline'
 WHERE kind = 'learning.lesson_preparation'
   AND status IN ('pending', 'running');

INSERT INTO job_events (job_id, ordinal, status, progress_current, message, created_at)
SELECT j.id,
       (SELECT coalesce(max(ordinal), -1) + 1 FROM job_events WHERE job_id = j.id),
       'cancelled',
       j.progress_current,
       j.progress_message,
       j.finished_at
  FROM jobs j
 WHERE j.kind = 'learning.lesson_preparation'
   AND j.status = 'cancelled'
   AND j.progress_message = 'Preparation starts again under the new pipeline';

-- The drafts, pending repairs and claim inventories a preparation job staged
-- for a lesson that is not ready, and the checkpoints saved for it.
UPDATE jobs
   SET staged_result_json = json_set(
         staged_result_json,
         '$.drafts',
         json(coalesce((SELECT json_group_object(draft.key, json(draft.value))
                          FROM json_each(jobs.staged_result_json, '$.drafts') AS draft
                         WHERE draft.key IN (SELECT id FROM learning_lessons
                                              WHERE preparation = 'ready')),
                       '{}')))
 WHERE kind = 'learning.lesson_preparation'
   AND json_type(staged_result_json, '$.drafts') = 'object';

DELETE FROM job_checkpoints
 WHERE job_id IN (SELECT id FROM jobs WHERE kind = 'learning.lesson_preparation')
   AND instr(key, '/') > 0
   AND substr(key, 1, instr(key, '/') - 1)
       NOT IN (SELECT id FROM learning_lessons WHERE preparation = 'ready');

-- The claims, their events, the audits, the review row and the teaching
-- findings of every lesson that is not ready.
DELETE FROM learning_lesson_claim_events
 WHERE claim_id IN (SELECT claim_id FROM learning_lesson_claims
                     WHERE lesson_id IN (SELECT id FROM learning_lessons
                                          WHERE preparation <> 'ready'));
DELETE FROM learning_lesson_claims
 WHERE lesson_id IN (SELECT id FROM learning_lessons WHERE preparation <> 'ready');
DELETE FROM learning_lesson_audits
 WHERE lesson_id IN (SELECT id FROM learning_lessons WHERE preparation <> 'ready');
DELETE FROM learning_lesson_reviews
 WHERE lesson_id IN (SELECT id FROM learning_lessons WHERE preparation <> 'ready');
DELETE FROM learning_lesson_teaching_findings
 WHERE lesson_id IN (SELECT id FROM learning_lessons WHERE preparation <> 'ready');

-- migration: 20261102110000_source_found_by_search
-- Whether the outline's research found a page, against a document or an address
-- the user chose when making the course: the sweep reads only what it found.
-- A web page saved before this column reads as found, as the sweep read every
-- outline page; a document can only be the user's choice.
ALTER TABLE learning_source_library ADD COLUMN found_by_search INTEGER NOT NULL DEFAULT 0 CHECK(found_by_search IN (0,1));
UPDATE learning_source_library SET found_by_search = 1 WHERE added_by = 'outline' AND kind = 'web';

-- migration: 20261102120000_studio_notebook_icon
-- The Studio gave each course's notebook the name of an icon, which the
-- notebook picker printed as text; it shows an emoji, as a new one does.
UPDATE journals SET icon = '📖'
 WHERE icon = 'book-open'
   AND id IN (SELECT journal_id FROM learning_memory WHERE journal_id IS NOT NULL);

-- migration: 20261104120000_file_intents
-- What the app did to a file it keeps under the lattice home, kept until the
-- file is dealt with. A sweep deletes a file only when a row here names it and
-- nothing else in this database claims it; a file no row names is kept,
-- whatever the other tables hold. 'import' is written before a library blob's
-- bytes and removed once its document commits; 'release' is written with the
-- delete that let a file go and removed once the file is gone or claimed
-- again. run_id is the process that wrote the row, so a sweep leaves an import
-- that is still running alone.
CREATE TABLE file_intents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    store TEXT NOT NULL
        CHECK (store IN ('library', 'web_snapshot', 'chat_image', 'attachment')),
    kind TEXT NOT NULL CHECK (kind IN ('import', 'release')),
    name TEXT NOT NULL,
    run_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX idx_file_intents_store_name ON file_intents (store, name);

-- migration: 20261105000000_learning_code_review_drills
-- Code review drills (docs/design/2026-11-04-code-review-drills.md, section 2): the bank of built drills.
--
-- A drill is code with planted, proven defects and the key that lists them. The suite and the killing tests inside
-- the key's proofs are what a learner's fix is later run against; the learner never reads them.

CREATE TABLE learning_drills (
    id TEXT PRIMARY KEY,
    language TEXT NOT NULL,
    title TEXT NOT NULL,
    -- What the code is about.
    domain TEXT NOT NULL,
    -- The course whose topic gave the domain, when one did. Deleting the course leaves the drill.
    program_id TEXT REFERENCES learning_programs(id) ON DELETE SET NULL,
    spec_json TEXT NOT NULL CHECK(json_valid(spec_json)),
    -- The code before any issue was planted.
    clean_files_json TEXT NOT NULL CHECK(json_valid(clean_files_json)),
    -- The code the learner reviews.
    files_json TEXT NOT NULL CHECK(json_valid(files_json)),
    key_json TEXT NOT NULL CHECK(json_valid(key_json)),
    -- How the drill was made: the repairs of the clean review, each proof, the mutations dropped and why, the blind
    -- review and its assessment, and the model of every call.
    evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json)),
    -- The hidden suite, and what it and the proofs ran on (`builtin-python`). Both are null without a runner.
    suite TEXT,
    runner TEXT,
    -- The model that built the drill, as the server reports it.
    model TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('ready','taken')),
    created_at INTEGER NOT NULL,
    taken_at INTEGER,
    CHECK((status = 'ready' AND taken_at IS NULL) OR (status = 'taken' AND taken_at IS NOT NULL)),
    CHECK((suite IS NULL) = (runner IS NULL))
) STRICT;

-- The oldest ready drill of a language.
CREATE INDEX learning_drills_bank ON learning_drills(language, status, created_at);
-- The domain of a language used least recently.
CREATE INDEX learning_drills_domains ON learning_drills(language, domain, created_at);
-- Deleting a course finds its drills.
CREATE INDEX learning_drills_program ON learning_drills(program_id) WHERE program_id IS NOT NULL;

-- The patterns a drill's key holds, for the bank's lookups.
CREATE TABLE learning_drill_patterns (
    drill_id TEXT NOT NULL REFERENCES learning_drills(id) ON DELETE CASCADE,
    pattern_id TEXT NOT NULL,
    PRIMARY KEY(drill_id, pattern_id)
) STRICT;

CREATE INDEX learning_drill_patterns_pattern ON learning_drill_patterns(pattern_id, drill_id);

-- migration: 20261105010000_learning_code_review_attempts
-- Code review drills (docs/design/2026-11-04-code-review-drills.md, sections 1 and 4): a learner's attempt at a drill.
--
-- An attempt opens when a drill is taken from the bank, and the learner submits what they found and, when they wrote
-- one, their fix. A job grades it against the drill's key. A grader that gives no assessment leaves the attempt
-- `couldnt_grade` with its error, which a regrade tries again; it is never a score.

CREATE TABLE learning_drill_attempts (
    id TEXT PRIMARY KEY,
    drill_id TEXT NOT NULL REFERENCES learning_drills(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK(mode IN ('practice','interview','rapid')),
    started_at INTEGER NOT NULL,
    submitted_at INTEGER,
    -- As the client measured it.
    time_spent_ms INTEGER CHECK(time_spent_ms IS NULL OR time_spent_ms >= 0),
    -- The learner's own findings, and the drill's files as they left them when they wrote a fix.
    findings_json TEXT CHECK(findings_json IS NULL OR json_valid(findings_json)),
    fix_files_json TEXT CHECK(fix_files_json IS NULL OR json_valid(fix_files_json)),
    status TEXT NOT NULL CHECK(status IN ('open','submitted','graded','couldnt_grade')),
    -- The grade: the judge's assessment, the score's parts, the rating of each key issue's pattern as
    -- [{pattern, rating}] for the schedule, and what came of the fix for each key issue.
    assessment_json TEXT CHECK(assessment_json IS NULL OR json_valid(assessment_json)),
    score_json TEXT CHECK(score_json IS NULL OR json_valid(score_json)),
    ratings_json TEXT CHECK(ratings_json IS NULL OR json_valid(ratings_json)),
    fix_json TEXT CHECK(fix_json IS NULL OR json_valid(fix_json)),
    -- The model that graded, or tried to, as the server names it. Null when no model could be reached.
    grader_model TEXT,
    graded_at INTEGER,
    -- Why the grader gave no assessment.
    grading_error TEXT,
    -- How many times a grade was asked for again.
    regrades INTEGER NOT NULL DEFAULT 0 CHECK(regrades >= 0),
    CHECK((status = 'open') = (submitted_at IS NULL)),
    CHECK((status = 'open') = (findings_json IS NULL)),
    CHECK((status = 'open') = (time_spent_ms IS NULL)),
    CHECK(status <> 'open' OR fix_files_json IS NULL),
    CHECK((status = 'graded') = (assessment_json IS NOT NULL)),
    CHECK((status = 'graded') = (score_json IS NOT NULL)),
    CHECK((status = 'graded') = (ratings_json IS NOT NULL)),
    CHECK((status = 'graded') = (graded_at IS NOT NULL)),
    CHECK(status <> 'graded' OR grader_model IS NOT NULL),
    CHECK(status IN ('graded','couldnt_grade') OR grader_model IS NULL),
    CHECK(status <> 'graded' OR (fix_files_json IS NOT NULL) = (fix_json IS NOT NULL)),
    CHECK(status = 'graded' OR fix_json IS NULL),
    CHECK((status = 'couldnt_grade') = (grading_error IS NOT NULL))
) STRICT;

-- Deleting a drill finds its attempts.
CREATE INDEX learning_drill_attempts_drill ON learning_drill_attempts(drill_id);

-- migration: 20261105020000_learning_code_review_passages
-- Spot-the-errors drills (docs/design/2026-11-05-spot-the-errors-drills.md, section 6): a drill is code, or an
-- explanation of a passage of one of a course's sources.
--
-- `material` says which. A drill on a passage has no language, and keeps in `source_json` the passage its
-- explanation was written from: the source version, the byte range of the passage in it, its title and its text.
--
-- `language` loses its NOT NULL by SQLite's documented procedure for constraint-only changes
-- (lang_altertable.html#otheralter), as 20261016100000 does: sqlx-sqlite runs every migration inside a transaction
-- where PRAGMA foreign_keys=OFF is a no-op, so a copy/drop/rename rebuild would cascade-delete every drill's pattern
-- rows and attempts on DROP. Removing a NOT NULL never invalidates a stored row, so no row is copied or moved. The
-- columns are added after it, which reloads the edited schema and bumps the schema cookie so pooled connections
-- reload it too; their CHECKs are tested against every stored row as they are added.

PRAGMA writable_schema = ON;

UPDATE sqlite_schema
SET sql = replace(sql, 'language TEXT NOT NULL,', 'language TEXT,')
WHERE type = 'table' AND name = 'learning_drills';

-- RESET turns writable_schema off and reparses the edited schema; a syntax
-- error fails the migration here and the transaction rolls the edit back.
PRAGMA writable_schema = RESET;

ALTER TABLE learning_drills ADD COLUMN material TEXT NOT NULL DEFAULT 'code'
    CHECK(material IN ('code','passage'))
    CHECK((material = 'code') = (language IS NOT NULL));

ALTER TABLE learning_drills ADD COLUMN source_json TEXT
    CHECK(source_json IS NULL OR json_valid(source_json))
    CHECK((material = 'passage') = (source_json IS NOT NULL));

-- The oldest ready drill on a passage of a course, and the passages a course's drills were built on.
CREATE INDEX learning_drills_course_bank ON learning_drills(program_id, status, created_at)
    WHERE material = 'passage';

-- Fail (and roll back) unless a drill's language may now be null.
CREATE TABLE _lattice_drill_passages_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _lattice_drill_passages_guard (ok)
SELECT "notnull" = 0 FROM pragma_table_info('learning_drills') WHERE name = 'language';
DROP TABLE _lattice_drill_passages_guard;

-- migration: 20261107000000_published_lesson_text_edit_is_not_a_course_change
-- A learner's edit of a sentence in a published lesson changes only that
-- section's body. It is not a change to the course content a lesson being
-- prepared was based on, so it leaves `content_revision` alone. Every other
-- update to a block, and every update to a block of a lesson not yet ready,
-- counts as before.
DROP TRIGGER learning_block_content_updated;
CREATE TRIGGER learning_block_content_updated AFTER UPDATE ON learning_blocks
WHEN NOT (
    OLD.lesson_id IS NEW.lesson_id
    AND OLD.ordinal IS NEW.ordinal
    AND OLD.kind IS NEW.kind
    AND OLD.title IS NEW.title
    AND OLD.source_ids_json IS NEW.source_ids_json
    AND OLD.rubric_json IS NEW.rubric_json
    AND EXISTS (SELECT 1 FROM learning_lessons WHERE id = NEW.lesson_id AND preparation = 'ready')
)
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1
    WHERE id IN (SELECT program_id FROM learning_lessons WHERE id IN (OLD.lesson_id, NEW.lesson_id));
END;

-- migration: 20261107000100_job_cause_code
-- The wire code of the error that made a job fail or defer (`ErrorCode`, e.g. NETWORK_ERROR), beside `error_code`,
-- which is the job runtime's own outcome vocabulary. NULL for rows written before this and for outcomes with no error.
ALTER TABLE jobs ADD COLUMN cause_code TEXT;

-- migration: 20261107000200_jobs_recovery_count
-- A job that keeps ending the process stops being resumed (docs: never-stuck design, item 2).
--
-- `saved_work` is bumped whenever a running job saves something: a checkpoint, advanced progress, a staged result.
-- Each recovery that resumes a job leaves `recovery_mark` at the `saved_work` it saw and sets `unsaved_starts`. A
-- recovery that finds the job running with `saved_work` still at its mark, and `unsaved_starts` set, fails it. An
-- orderly end (suspend, deferral) clears `unsaved_starts`.

ALTER TABLE jobs ADD COLUMN saved_work INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN recovery_mark INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN unsaved_starts INTEGER NOT NULL DEFAULT 0;

-- migration: 20261107000300_preparation_ended_by_the_update
-- Lesson preparation that failed, was paused or was interrupted under the
-- pipeline the clean slate replaced lost its unready lessons' drafts and
-- checkpoints to it. It ends the way the clean slate ended unfinished
-- preparation, and says an update ended it.

INSERT INTO job_events (job_id, ordinal, status, progress_current, message, created_at)
SELECT j.id,
       (SELECT coalesce(max(ordinal), -1) + 1 FROM job_events WHERE job_id = j.id),
       'cancelled',
       j.progress_current,
       'Preparation starts again under the new pipeline',
       CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)
  FROM jobs j
 WHERE j.kind = 'learning.lesson_preparation'
   AND j.status IN ('failed', 'cancelled', 'interrupted')
   AND j.progress_message <> 'Preparation starts again under the new pipeline'
   AND j.finished_at < (SELECT CAST((julianday(installed_on) - 2440587.5) * 86400000 AS INTEGER)
                          FROM _sqlx_migrations WHERE version = 20261102100000);

UPDATE jobs
   SET status = 'cancelled',
       error_code = 'ended_by_update',
       error_message = NULL,
       cause_code = NULL,
       retry_not_before = NULL,
       result_ref = NULL,
       progress_message = 'Preparation starts again under the new pipeline'
 WHERE kind = 'learning.lesson_preparation'
   AND ((status = 'cancelled'
         AND progress_message = 'Preparation starts again under the new pipeline')
        OR (status IN ('failed', 'cancelled', 'interrupted')
            AND finished_at < (SELECT CAST((julianday(installed_on) - 2440587.5) * 86400000 AS INTEGER)
                                 FROM _sqlx_migrations WHERE version = 20261102100000)));

-- migration: 20261107010000_teaching_finding_summary
-- A teaching finding's summary: what is wrong, in plain words for the user.
--
-- `note` stays what the repairs read, written for the model, and is no longer shown. A row recorded before this
-- column has no summary; it is read back with one made from its note.

ALTER TABLE learning_lesson_teaching_findings ADD COLUMN summary TEXT;

-- migration: 20261107020000_teaching_finding_resolution
-- A teaching finding knows the sentence it is about, and can be resolved.
--
-- `sentence` is the whole sentence a sentence-level quotation finding is about. A row recorded before this column
-- has none; it is read back with the sentence its note completes, when it completes one.
--
-- A waiting finding is resolved when the user adds a source that supports the sentence ('source_added').
-- `resolution` and `resolved_at` are set together, and only in the 'resolved' state. That a sentence was removed
-- from the lesson is not stored: it is worked out from the claims' ledger and the section's text when the review is read.
--
-- The state's CHECK names the states, so adding 'resolved' rebuilds the table: copy, drop, rename. Nothing refers to
-- this table, so the drop cascades to no other rows.

CREATE TABLE learning_lesson_teaching_findings_resolution (
  lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE,
  finding_key TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('teaching','answer_key','structure','quotation')),
  site TEXT NOT NULL CHECK(site IN ('lesson','section','question')),
  unit_index INTEGER CHECK((site = 'lesson') = (unit_index IS NULL) AND (unit_index IS NULL OR unit_index >= 0)),
  unit_title TEXT NOT NULL,
  unit_sha256 TEXT NOT NULL,
  note TEXT NOT NULL,
  summary TEXT,
  passage TEXT,
  sentence TEXT,
  repairs INTEGER NOT NULL CHECK(repairs >= 0),
  state TEXT NOT NULL CHECK(state IN ('waiting','kept','resolved')),
  job_id TEXT,
  found_at INTEGER NOT NULL,
  kept_at INTEGER CHECK((state = 'kept') = (kept_at IS NOT NULL)),
  resolution TEXT CHECK(resolution IN ('source_added')),
  resolved_at INTEGER,
  CHECK((state = 'resolved') = (resolution IS NOT NULL)),
  CHECK((state = 'resolved') = (resolved_at IS NOT NULL)),
  PRIMARY KEY(lesson_id, finding_key)
);

INSERT INTO learning_lesson_teaching_findings_resolution
  (lesson_id, finding_key, kind, site, unit_index, unit_title, unit_sha256, note, summary, passage, repairs, state, job_id, found_at, kept_at)
SELECT lesson_id, finding_key, kind, site, unit_index, unit_title, unit_sha256, note, summary, passage, repairs, state, job_id, found_at, kept_at
FROM learning_lesson_teaching_findings;

DROP TABLE learning_lesson_teaching_findings;

ALTER TABLE learning_lesson_teaching_findings_resolution RENAME TO learning_lesson_teaching_findings;

-- migration: 20261107030000_teaching_finding_part_changed
-- When the user last changed the section a teaching finding is about.
--
-- A finding whose note was written before that moment is shown as possibly out of date. A row recorded before this
-- column has no such moment.

ALTER TABLE learning_lesson_teaching_findings ADD COLUMN part_changed_at INTEGER;

-- migration: 20261107100000_learning_drills_in_course
-- Review drills in the course (docs/design/2026-11-07-drills-in-the-course.md, sections 5 and 7): every drill is
-- built from one lesson of a course.
--
-- A drill keeps the lesson it was built from, and drills from before have none. The shelf index replaces the bank's
-- older indexes by language, by course, by program and by domain. Each pattern of a material and each lesson of a
-- course has a schedule, written once a review has rated it, and a lesson records whether it can be drilled in code
-- or in passages, with the basis the decision rested on.

ALTER TABLE learning_drills ADD COLUMN lesson_id TEXT REFERENCES learning_lessons(id) ON DELETE SET NULL;

DROP INDEX learning_drills_bank;
DROP INDEX learning_drills_course_bank;
DROP INDEX learning_drills_program;
DROP INDEX learning_drills_domains;

CREATE INDEX learning_drills_shelf ON learning_drills(program_id, material, language, status, created_at);
CREATE INDEX learning_drills_lesson ON learning_drills(lesson_id) WHERE lesson_id IS NOT NULL;

CREATE TABLE learning_drill_pattern_schedules (
    material TEXT NOT NULL CHECK(material = 'passage' OR material GLOB 'code:?*'),
    pattern_id TEXT NOT NULL,
    stability REAL NOT NULL,
    difficulty REAL NOT NULL,
    last_reviewed_at INTEGER NOT NULL,
    due_at INTEGER NOT NULL,
    interval_days INTEGER NOT NULL CHECK(interval_days >= 0),
    review_count INTEGER NOT NULL CHECK(review_count >= 1),
    lapses INTEGER NOT NULL CHECK(lapses >= 0),
    PRIMARY KEY(material, pattern_id)
) STRICT;

CREATE TABLE learning_drill_lesson_schedules (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    stability REAL NOT NULL,
    difficulty REAL NOT NULL,
    last_reviewed_at INTEGER NOT NULL,
    due_at INTEGER NOT NULL,
    interval_days INTEGER NOT NULL CHECK(interval_days >= 0),
    review_count INTEGER NOT NULL CHECK(review_count >= 1),
    lapses INTEGER NOT NULL CHECK(lapses >= 0),
    PRIMARY KEY(program_id, lesson_id),
    FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX learning_drill_lesson_schedules_lesson ON learning_drill_lesson_schedules(lesson_id);

CREATE TABLE learning_drill_lesson_fits (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    material TEXT NOT NULL CHECK(material IN ('code','passage')),
    fits INTEGER NOT NULL CHECK(fits IN (0,1)),
    basis TEXT NOT NULL,
    decided_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, lesson_id, material),
    FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX learning_drill_lesson_fits_lesson ON learning_drill_lesson_fits(lesson_id);

-- migration: 20261108000000_form_items_keep_their_key
-- A form keeps the answer key, explanation and wrong-choice reasons it was drawn with, so editing a
-- question in the bank does not regrade or contradict a quiz that is already open. Candidates never
-- changed before this, so each existing form item takes what its candidate has now. The three are
-- written together: a NULL key_json means the form has no copy and reads the bank.
ALTER TABLE learning_assessment_form_items ADD COLUMN key_json TEXT;
ALTER TABLE learning_assessment_form_items ADD COLUMN explanation TEXT;
ALTER TABLE learning_assessment_form_items ADD COLUMN distractor_rationales_json TEXT;

UPDATE learning_assessment_form_items
SET key_json = (
        SELECT k.key_json
        FROM learning_assessment_answer_keys k
        WHERE k.candidate_id = learning_assessment_form_items.candidate_id
    ),
    explanation = (
        SELECT k.explanation
        FROM learning_assessment_answer_keys k
        WHERE k.candidate_id = learning_assessment_form_items.candidate_id
    ),
    distractor_rationales_json = (
        SELECT k.distractor_rationales_json
        FROM learning_assessment_answer_keys k
        WHERE k.candidate_id = learning_assessment_form_items.candidate_id
    );

-- migration: 20261108100000_learning_drill_passage_checks
-- Whether a passage of a course's source teaches a lesson of the course, as the passage check judged it
-- (docs/design/2026-11-07-drills-in-the-course.md, section 4). A passage is judged once for a lesson; a verdict made on
-- another basis (the check's text and the lesson's module, title and objective) is asked again.

CREATE TABLE learning_drill_passage_checks (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    start_byte INTEGER NOT NULL CHECK(start_byte >= 0),
    end_byte INTEGER NOT NULL CHECK(end_byte > start_byte),
    basis TEXT NOT NULL,
    teaches INTEGER NOT NULL CHECK(teaches IN (0,1)),
    reason TEXT NOT NULL,
    model TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, lesson_id, version_id, start_byte, end_byte),
    FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE,
    FOREIGN KEY(program_id, version_id) REFERENCES learning_source_versions(program_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX learning_drill_passage_checks_version ON learning_drill_passage_checks(program_id, version_id);

-- migration: 20261108120000_learning_drill_code_checks
-- Whether a lesson of a course teaches something code can show, as the code fit check judged it
-- (docs/design/2026-11-07-drills-in-the-course.md, section 3). A lesson is judged once; a verdict made on another
-- basis (the check's text and the lesson's module, title and objective) is asked again.

CREATE TABLE learning_drill_code_checks (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    basis TEXT NOT NULL,
    teaches INTEGER NOT NULL CHECK(teaches IN (0,1)),
    reason TEXT NOT NULL,
    model TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, lesson_id),
    FOREIGN KEY(program_id, lesson_id) REFERENCES learning_lessons(program_id, id) ON DELETE CASCADE
) STRICT;

-- migration: 20261109000000_only_an_outline_change_is_a_course_change
-- `learning_programs.content_revision` is now the outline revision. It moves
-- when a module or lesson of the outline is added, removed or moved, or when a
-- field the lesson writer is given changes: the program's goal and prior
-- knowledge, a module's fields, a lesson's title, objective and minutes.
-- Preparing, completing or editing a lesson, its blocks, questions and claim
-- rows are no change to the outline, so lessons queued together can each be
-- prepared and published in turn.
DROP TRIGGER IF EXISTS learning_program_content_changed;
DROP TRIGGER IF EXISTS learning_module_content_inserted;
DROP TRIGGER IF EXISTS learning_module_content_updated;
DROP TRIGGER IF EXISTS learning_module_content_deleted;
DROP TRIGGER IF EXISTS learning_lesson_content_inserted;
DROP TRIGGER IF EXISTS learning_lesson_content_updated;
DROP TRIGGER IF EXISTS learning_lesson_content_deleted;
DROP TRIGGER IF EXISTS learning_block_content_inserted;
DROP TRIGGER IF EXISTS learning_block_content_updated;
DROP TRIGGER IF EXISTS learning_block_content_deleted;
DROP TRIGGER IF EXISTS learning_question_content_inserted;
DROP TRIGGER IF EXISTS learning_question_content_updated;
DROP TRIGGER IF EXISTS learning_question_content_deleted;
DROP TRIGGER IF EXISTS learning_answer_content_inserted;
DROP TRIGGER IF EXISTS learning_answer_content_updated;
DROP TRIGGER IF EXISTS learning_answer_content_deleted;

CREATE TRIGGER learning_program_content_changed
AFTER UPDATE OF goal, prior_knowledge ON learning_programs
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.id;
END;

CREATE TRIGGER learning_module_content_inserted AFTER INSERT ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.program_id;
END;
CREATE TRIGGER learning_module_content_updated AFTER UPDATE ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id IN (OLD.program_id, NEW.program_id);
END;
CREATE TRIGGER learning_module_content_deleted AFTER DELETE ON learning_modules
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = OLD.program_id;
END;

CREATE TRIGGER learning_lesson_content_inserted AFTER INSERT ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = NEW.program_id;
END;
CREATE TRIGGER learning_lesson_content_updated
AFTER UPDATE OF program_id, module_id, ordinal, title, objective, estimated_minutes ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id IN (OLD.program_id, NEW.program_id);
END;
CREATE TRIGGER learning_lesson_content_deleted AFTER DELETE ON learning_lessons
BEGIN
    UPDATE learning_programs SET content_revision = content_revision + 1 WHERE id = OLD.program_id;
END;

-- migration: 20261109010000_job_rank
-- Where a job stands in its course's backlog, so the inference scheduler serves a course's lessons in course order
-- (docs: course preparation, piece 4). Set when a ranked kind's job is admitted, copied to its retries; lower runs
-- first. Jobs saved before this carry none and are served as unranked work.

ALTER TABLE jobs ADD COLUMN rank INTEGER;

-- migration: 20261109020000_learning_course_plans
-- What each lesson of a course teaches, named as topics and made once per outline revision before any lesson is written
-- (docs/design/2026-11-08-course-preparation.md, piece 2). Lessons are written against this plan, never against each
-- other's output. One row per lesson, so one lesson's entry can be replaced without touching the others; a revision is
-- planned when every one of its lessons has a row. entry_revision counts the replacements of an entry.

CREATE TABLE learning_course_plan_lessons (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outline_revision INTEGER NOT NULL CHECK(outline_revision >= 0),
    lesson_id TEXT NOT NULL,
    entry_json TEXT NOT NULL CHECK(json_valid(entry_json)),
    entry_revision INTEGER NOT NULL DEFAULT 1 CHECK(entry_revision >= 1),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, outline_revision, lesson_id)
) STRICT;

-- migration: 20261109030000_learning_course_plan_history
-- The entries a lesson's course plan held before the learner changed it by hand or asked for a change
-- (docs/design/2026-11-08-course-preparation.md, piece 2). A stack per lesson: a change adds the entry it replaced,
-- tagged with the entry_revision that entry had, and an undo takes the newest one back out.

CREATE TABLE learning_course_plan_entry_history (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outline_revision INTEGER NOT NULL CHECK(outline_revision >= 0),
    lesson_id TEXT NOT NULL,
    entry_revision INTEGER NOT NULL CHECK(entry_revision >= 1),
    entry_json TEXT NOT NULL CHECK(json_valid(entry_json)),
    replaced_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, outline_revision, lesson_id, entry_revision)
) STRICT;

-- migration: 20261109100000_learning_exercise_sessions
-- Exercise sessions, their scorecards, the course's practice profile and fit, and the
-- new activity kind they run under.
--
-- The kind lives in a CHECK on learning_practical_activities, which SQLite keeps in the
-- stored CREATE TABLE text. sqlx-sqlite runs every migration inside a transaction
-- (it ignores `-- no-transaction`), where a DROP of a parent table cascades deletes
-- to its children, so the table is never rebuilt. The stored text is edited in place,
-- by the procedure 20261016100000_learning_delete_cascades.sql uses and explains.

PRAGMA writable_schema = ON;

UPDATE sqlite_schema
SET sql = replace(
    sql,
    '''project'',''interview'',''conversation'',''writing_revision'',''custom''',
    '''project'',''interview'',''conversation'',''writing_revision'',''custom'',''exercise'''
)
WHERE type = 'table' AND name = 'learning_practical_activities';

UPDATE sqlite_schema
SET sql = replace(
    sql,
    'material = ''passage'' OR material GLOB ''code:?*''',
    'material = ''passage'' OR material GLOB ''code:?*'' OR material GLOB ''problem:?*'''
)
WHERE type = 'table' AND name = 'learning_drill_pattern_schedules';

PRAGMA writable_schema = RESET;

-- Fail (and roll back) unless the new kind is in force. Creating and dropping a
-- main-schema table also bumps the schema cookie, so pooled connections reload.
CREATE TABLE _lattice_exercise_kind_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _lattice_exercise_kind_guard (ok)
SELECT instr(sql, '''exercise''') > 0
FROM sqlite_schema
WHERE type = 'table' AND name = 'learning_practical_activities';
DROP TABLE _lattice_exercise_kind_guard;

CREATE TABLE _lattice_problem_material_guard (ok INTEGER NOT NULL CHECK (ok = 1));
INSERT INTO _lattice_problem_material_guard (ok)
SELECT instr(sql, 'GLOB ''problem:?*''') > 0
FROM sqlite_schema
WHERE type = 'table' AND name = 'learning_drill_pattern_schedules';
DROP TABLE _lattice_problem_material_guard;

CREATE TABLE learning_exercise_sessions (
    id TEXT PRIMARY KEY REFERENCES learning_simulation_sessions(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    activity_id TEXT NOT NULL REFERENCES learning_practical_activities(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    form TEXT NOT NULL CHECK(form IN ('build','repair','complete','arrange')),
    setting TEXT NOT NULL CHECK(setting IN ('coached','mock','watched')),
    stage TEXT NOT NULL CHECK(stage IN ('understand','examples','plan','make','check','review','reproduce','locate','fix','verify','build')),
    budget_seconds INTEGER CHECK(budget_seconds IS NULL OR budget_seconds > 0),
    active_ms INTEGER NOT NULL DEFAULT 0 CHECK(active_ms >= 0),
    opened_at INTEGER,
    draft_json TEXT NOT NULL,
    pending_cue_json TEXT,
    submitted_at INTEGER,
    solution_seen_at INTEGER,
    finished_at INTEGER,
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    created_at INTEGER NOT NULL
);
CREATE INDEX learning_exercise_sessions_program ON learning_exercise_sessions(program_id, created_at DESC);

CREATE TABLE learning_exercise_session_events (
    session_id TEXT NOT NULL REFERENCES learning_exercise_sessions(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    kind TEXT NOT NULL CHECK(kind IN ('stage','check','example','hint','setting','opened','closed','draft_seen','solution_seen')),
    payload_json TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY(session_id, ordinal)
);

CREATE TABLE learning_coding_examples (
    session_id TEXT NOT NULL REFERENCES learning_exercise_sessions(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    args_json TEXT NOT NULL,
    expected TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK(verdict IN ('right','wrong','invalid')),
    reference_actual TEXT,
    why_invalid TEXT,
    catches_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(session_id, ordinal)
);

ALTER TABLE learning_practical_runs ADD COLUMN exercise_session_id TEXT REFERENCES learning_exercise_sessions(id) ON DELETE SET NULL;
ALTER TABLE learning_practical_runs ADD COLUMN scope TEXT CHECK(scope IS NULL OR scope IN ('shown','all','input'));
CREATE INDEX learning_practical_runs_exercise_session ON learning_practical_runs(exercise_session_id, created_at) WHERE exercise_session_id IS NOT NULL;
ALTER TABLE learning_practical_run_checks ADD COLUMN detail_json TEXT;

CREATE TABLE learning_scorecards (
    session_id TEXT NOT NULL REFERENCES learning_simulation_sessions(id) ON DELETE CASCADE,
    criterion_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('observed','insufficient_evidence')),
    points INTEGER CHECK(points IS NULL OR points >= 0),
    max_points INTEGER NOT NULL CHECK(max_points > 0),
    evidence_json TEXT NOT NULL,
    feedback TEXT NOT NULL,
    next_step TEXT NOT NULL,
    PRIMARY KEY(session_id, criterion_id),
    CHECK((status = 'observed') = (points IS NOT NULL)),
    CHECK(points IS NULL OR points <= max_points)
);

CREATE TABLE learning_exercise_debriefs (
    session_id TEXT PRIMARY KEY REFERENCES learning_exercise_sessions(id) ON DELETE CASCADE,
    approach TEXT NOT NULL,
    complexity TEXT NOT NULL,
    ratings_json TEXT NOT NULL,
    model TEXT NOT NULL,
    written_at INTEGER NOT NULL
);

CREATE TABLE learning_practice_profiles (
    program_id TEXT PRIMARY KEY REFERENCES learning_programs(id) ON DELETE CASCADE,
    details TEXT NOT NULL DEFAULT '',
    language TEXT,
    interview_at INTEGER,
    company TEXT,
    role TEXT,
    revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
    updated_at INTEGER NOT NULL
);

CREATE TABLE learning_practice_fits (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    basis TEXT NOT NULL,
    fits INTEGER NOT NULL CHECK(fits IN (0,1)),
    reason TEXT NOT NULL,
    model TEXT NOT NULL,
    decided_at INTEGER NOT NULL,
    PRIMARY KEY (program_id, kind)
);

-- migration: 20261110000000_teaching_finding_identity
-- How a teaching finding's key identifies it.
--
-- 'place': the kind and the part (`teaching:section-3`), every row recorded before this column. While its part's text
-- is unchanged, such a row stands for every finding of its kind at its part.
-- 'finding': the finding's own id (`plan/used/section-3/5f0c9a1be2d44a07`), one row per finding.

ALTER TABLE learning_lesson_teaching_findings ADD COLUMN identity TEXT NOT NULL DEFAULT 'place' CHECK(identity IN ('place','finding'));

-- migration: 20261112000000_code_example_claims
-- Code example claims saved before the ledger recorded the run each stands
-- for: the run's id is the one their statement names.
INSERT INTO learning_lesson_claim_events (claim_id, ordinal, actor, kind, payload_json, job_id, at)
SELECT e.claim_id,
       (SELECT MAX(m.ordinal) + 1 FROM learning_lesson_claim_events m WHERE m.claim_id = e.claim_id),
       'machine',
       'code_example',
       json_object(
           'event', json_object(
               'kind', 'code_example',
               'observation', substr(json_extract(e.payload_json, '$.event.statement'), 18,
                                     length(json_extract(e.payload_json, '$.event.statement')) - 62)),
           'appVersion', json_extract(e.payload_json, '$.appVersion'),
           'checkerModel', json_extract(e.payload_json, '$.checkerModel')),
       e.job_id,
       e.at
  FROM learning_lesson_claim_events e
 WHERE e.kind = 'extracted'
   AND e.ordinal = (SELECT MIN(f.ordinal) FROM learning_lesson_claim_events f WHERE f.claim_id = e.claim_id)
   AND json_extract(e.payload_json, '$.event.statement') LIKE 'The code example % runs to completion with the output it shows.'
   AND NOT EXISTS (SELECT 1 FROM learning_lesson_claim_events c
                    WHERE c.claim_id = e.claim_id AND c.kind = 'classified');

-- migration: 20261114120000_tutor_card_askings
-- A card the tutor asked through ask_card, at the review count it had then.
-- A recall is recorded only for a card asked since its last review.
CREATE TABLE tutor_card_askings (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    review_count INTEGER NOT NULL,
    asked_at INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, card_id, review_count)
);

-- migration: 20261114130000_conversation_names
-- What a conversation has shown its model, under the names it gave each thing:
-- a name keeps its meaning for the whole conversation, so a later turn's
-- reply or tool call resolves it. `position` is the order the names were
-- given in. No message column: a name outlives the message that first showed it.
CREATE TABLE conversation_names (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    prefix TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    under_prefix TEXT,
    under_ordinal INTEGER,
    reference TEXT NOT NULL,
    PRIMARY KEY (conversation_id, position)
);

-- migration: 20261119000000_vault_note_index_and_mirror_state
-- Maps each mirrored vault note to its current indexed document row so edits
-- supersede the previous draft instead of duplicating it in RAG and CAS, and
-- removals resolve the stored document id regardless of CAS file_path rewriting.
CREATE TABLE IF NOT EXISTS vault_note_documents (
    note_id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL UNIQUE REFERENCES documents(id) ON DELETE CASCADE
);

-- Tracks the SHA-256 hex digest of the markdown file last observed/written by
-- Lattice so writeback does not overwrite newer external edits and watcher
-- imports do not loop back through the outbox. Stored outside
-- `vault_write_outbox` so settling/acknowledging an outbox entry does not erase
-- the baseline digest for subsequent edits.
CREATE TABLE IF NOT EXISTS vault_mirror_state (
    note_id TEXT PRIMARY KEY NOT NULL,
    last_mirrored_sha256 TEXT NOT NULL
);

-- migration: 20261121000000_job_revision
ALTER TABLE jobs ADD COLUMN revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0);

CREATE TRIGGER jobs_revision AFTER UPDATE ON jobs
WHEN NEW.revision = OLD.revision
BEGIN
    UPDATE jobs SET revision = OLD.revision + 1 WHERE id = NEW.id;
END;

-- migration: 20261121010000_vault_mirror_writing
-- The digest of a file Lattice has started writing. A write that lands
-- before its baseline is recorded is still recognised as Lattice's own.
ALTER TABLE vault_mirror_state ADD COLUMN writing_sha256 TEXT;

-- migration: 20261122000000_vault_mirror_text
-- The digest of the note's title and text as of its last sync with its file,
-- whichever side made it.
ALTER TABLE vault_mirror_state ADD COLUMN mirrored_text_sha256 TEXT;

-- migration: 20261122010000_vault_conflicts
-- Unread vault conflict notices recorded atomically alongside the conflict resolution,
-- so conflicts resolved during startup or before listeners mount are surfaced until dismissed.
CREATE TABLE IF NOT EXISTS vault_conflicts (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    note_id TEXT NOT NULL,
    note_title TEXT NOT NULL,
    copy_id TEXT,
    copy_title TEXT,
    set_aside_path TEXT,
    created_at TEXT NOT NULL
);

-- migration: 20261126000000_content_edits
CREATE TABLE content_edits (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    content_key TEXT NOT NULL,
    scope_feature TEXT NOT NULL,
    scope_container TEXT NOT NULL,
    seq INTEGER NOT NULL,
    origin_json TEXT NOT NULL,
    target_json TEXT,
    ops_json TEXT NOT NULL,
    inverse_json TEXT NOT NULL,
    before_revision TEXT NOT NULL,
    after_revision TEXT NOT NULL,
    reverts_edit_id TEXT REFERENCES content_edits(id) ON DELETE SET NULL,
    request_sha256 TEXT NOT NULL,
    outcome_json TEXT,
    app_version TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(kind, content_key, seq)
) STRICT;
CREATE INDEX content_edits_by_scope
    ON content_edits(scope_feature, scope_container, created_at);

CREATE TABLE content_edit_receipts (
    edit_id TEXT NOT NULL REFERENCES content_edits(id) ON DELETE CASCADE,
    reactor TEXT NOT NULL,
    receipt_json TEXT NOT NULL,
    PRIMARY KEY(edit_id, reactor)
) STRICT;

CREATE TRIGGER content_edits_leave_with_their_course
AFTER DELETE ON learning_programs
BEGIN
    DELETE FROM content_edits WHERE scope_feature='learning' AND scope_container=OLD.id;
END;
CREATE TRIGGER content_edits_leave_with_their_deck
AFTER DELETE ON study_decks
BEGIN
    DELETE FROM content_edits WHERE scope_feature='study' AND scope_container=OLD.id;
END;

-- migration: 20261203000000_learning_program_course_depth
ALTER TABLE learning_programs ADD COLUMN course_depth TEXT CHECK (course_depth IS NULL OR course_depth IN ('focused', 'course', 'deep_dive'));

-- migration: 20261203010000_learning_block_deep_dives
-- Persisted learner-requested deep dives per lesson block.
-- Stored in a child table so saving a deep dive never mutates `learning_blocks`
-- or bumps `learning_programs.content_revision`.
-- `section_sha256` is the hash of the title and verified text of the section
-- the deep dive was written from; a deep dive is read only while its section
-- still hashes to it.
CREATE TABLE learning_block_deep_dives (
  lesson_id TEXT NOT NULL,
  ordinal INTEGER NOT NULL,
  content TEXT NOT NULL,
  source_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(source_ids_json)),
  section_sha256 TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(lesson_id, ordinal),
  FOREIGN KEY(lesson_id, ordinal) REFERENCES learning_blocks(lesson_id, ordinal) ON DELETE CASCADE
);

-- migration: 20261204000000_course_tangent_prompts
-- A course tangent's course turn supplies its instructions and the facts of its
-- course and lesson. Creating a tangent used to store the same facts twice more:
-- as the conversation's own system prompt, and as the prompt of the course's
-- space, which went stale as the course changed. Either would tell the model
-- again what its turn already says. Clear exactly the prompts that creating a
-- tangent generated, and no other: each is matched from its fixed opening to its
-- fixed closing sentence, so a prompt the learner added to is left whole. GLOB,
-- not LIKE: it matches case and treats `_` as itself.
UPDATE conversations
SET system_prompt = NULL
WHERE id IN (SELECT conversation_id FROM learning_tangents)
  AND system_prompt GLOB 'You are an interactive AI study tutor for the course "*Help the learner explore their questions deeply while connecting insights back to the course concepts.';

UPDATE conversation_spaces
SET space_prompt = NULL
WHERE id GLOB 'space_learning_*'
  AND space_prompt GLOB 'You are a study guide tutor for the course "*). Help the learner explore side-questions and tangents deeply while connecting insights back to the course curriculum.';

-- migration: 20261205050000_course_tangent_sources
-- A course tangent's turn grounds its answers in the course's numbered
-- passages. Creating a tangent also linked every document and web source of the
-- course to the tangent's conversation, and made each document a member of the
-- course's space: a second set of sources that every turn read beside its
-- passages. The web sources held every version of every source, deleted ones
-- included, and the memberships took the course's documents out of General.
-- Remove exactly what creating a tangent wrote.
--
-- Creating a tangent wrote every row at the moment it created the conversation,
-- and a copy of the tangent kept those times. A row a turn later added, re-added
-- or opened carries a time of its own or the page's text, and stays. A
-- membership stays while a conversation of the space still links the document,
-- as every linked document is a member of its conversation's space.

CREATE TEMP TABLE course_tangent_documents AS
SELECT program_id, origin AS document_id
FROM learning_source_library
WHERE kind = 'document'
UNION
SELECT program_id, id
FROM learning_sources
WHERE url IS NULL;

CREATE TEMP TABLE course_tangent_creations AS
SELECT tangent.program_id, conversation.created_at
FROM learning_tangents tangent
JOIN conversations conversation ON conversation.id = tangent.conversation_id;

DELETE FROM conversation_web_sources
WHERE content IS NULL
  AND EXISTS (
    SELECT 1
    FROM learning_tangents tangent
    JOIN learning_sources source ON source.program_id = tangent.program_id
    JOIN course_tangent_creations creation ON creation.program_id = tangent.program_id
    WHERE tangent.conversation_id = conversation_web_sources.conversation_id
      AND source.url = conversation_web_sources.url
      AND creation.created_at = conversation_web_sources.added_at
  );

DELETE FROM conversation_documents
WHERE chunk_id IS NULL
  AND EXISTS (
    SELECT 1
    FROM learning_tangents tangent
    JOIN course_tangent_documents document ON document.program_id = tangent.program_id
    JOIN course_tangent_creations creation ON creation.program_id = tangent.program_id
    WHERE tangent.conversation_id = conversation_documents.conversation_id
      AND document.document_id = conversation_documents.document_id
      AND creation.created_at = conversation_documents.added_at
  );

DELETE FROM document_space_memberships
WHERE EXISTS (
    SELECT 1
    FROM course_tangent_documents document
    JOIN course_tangent_creations creation ON creation.program_id = document.program_id
    WHERE document_space_memberships.space_id = 'space_learning_' || document.program_id
      AND document.document_id = document_space_memberships.document_id
      AND creation.created_at = document_space_memberships.created_at
  )
  AND NOT EXISTS (
    SELECT 1
    FROM conversation_documents linked
    JOIN conversations conversation ON conversation.id = linked.conversation_id
    WHERE conversation.space_id = document_space_memberships.space_id
      AND linked.document_id = document_space_memberships.document_id
  );

DROP TABLE temp.course_tangent_documents;
DROP TABLE temp.course_tangent_creations;

-- migration: 20261211120000_git_review
-- Reviews of a repository's changes (docs/design/2026-12-11-review.md).
CREATE TABLE IF NOT EXISTS git_reviews (
    id TEXT PRIMARY KEY NOT NULL,
    root TEXT,                          -- canonical worktree root; NULL for a change
                                        -- request reviewed without a clone (§11.8)
    title TEXT NOT NULL,
    comparison_json TEXT NOT NULL,      -- ComparisonSpec as asked
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_git_reviews_root ON git_reviews(root, updated_at DESC);

-- Each resolution of a review's comparison. The latest is the one shown.
CREATE TABLE IF NOT EXISTS git_review_snapshots (
    id TEXT PRIMARY KEY NOT NULL,
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    base_commit TEXT,                   -- NULL for the empty tree
    merge_base TEXT,                    -- when the comparison used one
    head_kind TEXT NOT NULL CHECK (head_kind IN ('commit', 'index', 'worktree')),
    head_commit TEXT,                   -- for 'commit'; HEAD at the time otherwise
    source TEXT NOT NULL DEFAULT 'local' CHECK (source IN ('local', 'forge')),  -- §11.4
    fingerprint TEXT NOT NULL,
    truncated INTEGER NOT NULL DEFAULT 0 CHECK (truncated IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE (review_id, sequence)
);

-- The changed files a snapshot showed.
CREATE TABLE IF NOT EXISTS git_review_files (
    snapshot_id TEXT NOT NULL REFERENCES git_review_snapshots(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    old_path TEXT,
    status TEXT NOT NULL CHECK (status IN
        ('added', 'modified', 'deleted', 'renamed', 'copied', 'type_changed', 'submodule')),
    similarity INTEGER CHECK (similarity IS NULL OR similarity BETWEEN 0 AND 100),
    old_blob TEXT, new_blob TEXT,
    old_mode TEXT, new_mode TEXT,       -- a side that has a blob has its mode
    old_size INTEGER CHECK (old_size IS NULL OR old_size >= 0),
    new_size INTEGER CHECK (new_size IS NULL OR new_size >= 0),
    added INTEGER CHECK (added IS NULL OR added >= 0),   -- NULL until computed
    removed INTEGER CHECK (removed IS NULL OR removed >= 0),
    binary INTEGER NOT NULL DEFAULT 0 CHECK (binary IN (0, 1)),
    generated TEXT CHECK (generated IS NULL OR generated IN
        ('attribute', 'repository_glob', 'lockfile', 'minified', 'snapshot', 'vendored')),
                                        -- GeneratedReason, NULL when not generated
    whitespace_only INTEGER CHECK (whitespace_only IS NULL OR whitespace_only IN (0, 1)),
                                        -- NULL until computed
    position INTEGER NOT NULL CHECK (position >= 0),    -- tree order
    PRIMARY KEY (snapshot_id, path),
    CHECK ((added IS NULL) = (removed IS NULL)),
    CHECK (old_blob IS NULL OR old_mode IS NOT NULL),
    CHECK (new_blob IS NULL OR new_mode IS NOT NULL)
);

CREATE TABLE IF NOT EXISTS git_review_discussions (
    id TEXT PRIMARY KEY NOT NULL,
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    -- Where it is anchored now. No ON DELETE: a round is not deleted from under
    -- its discussions; deleting the review takes both.
    snapshot_id TEXT NOT NULL REFERENCES git_review_snapshots(id),
    path TEXT NOT NULL,
    side TEXT NOT NULL CHECK (side IN ('base', 'head')),
    start_line INTEGER NOT NULL CHECK (start_line >= 1),
    line_count INTEGER NOT NULL CHECK (line_count >= 1),
    anchor_json TEXT NOT NULL,          -- domain Anchor: blob, text, context
    anchor_status TEXT NOT NULL DEFAULT 'current'
        CHECK (anchor_status IN ('current', 'moved', 'outdated', 'file_gone')),
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'resolved')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_git_review_discussions_file
    ON git_review_discussions(review_id, path, start_line);
-- Deleting a review deletes its rounds, and each finds the discussions anchored to it.
CREATE INDEX IF NOT EXISTS idx_git_review_discussions_snapshot
    ON git_review_discussions(snapshot_id);

CREATE TABLE IF NOT EXISTS git_review_comments (
    id TEXT PRIMARY KEY NOT NULL,
    discussion_id TEXT NOT NULL REFERENCES git_review_discussions(id) ON DELETE CASCADE,
    author TEXT NOT NULL CHECK (author IN ('user', 'assistant', 'forge')),  -- forge: §11.6
    kind TEXT NOT NULL CHECK (kind IN ('comment', 'question', 'must_fix', 'nit', 'praise')),
    body TEXT NOT NULL,                 -- Markdown
    suggestion TEXT,                    -- replacement for the anchored lines
    status TEXT NOT NULL CHECK (status IN ('draft', 'posted')),
    conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,  -- the chat that drafted it
    message_id TEXT,                    -- the assistant message that drafted it
    sent_at INTEGER,                    -- last included in a handoff
    created_at INTEGER NOT NULL,
    edited_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_git_review_comments_discussion
    ON git_review_comments(discussion_id, created_at);
-- Deleting a conversation, any conversation, finds the comments it drafted.
CREATE INDEX IF NOT EXISTS idx_git_review_comments_conversation
    ON git_review_comments(conversation_id) WHERE conversation_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS git_review_marks (
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    viewed_blob TEXT NOT NULL,
    viewed_at INTEGER NOT NULL,
    PRIMARY KEY (review_id, path)
);

-- Text of index or worktree versions that git does not keep, held only
-- while an anchor or a later round's interdiff needs them.
CREATE TABLE IF NOT EXISTS git_review_kept_blobs (
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    blob TEXT NOT NULL,
    text TEXT NOT NULL,
    size INTEGER NOT NULL CHECK (size >= 0),
    kept_at INTEGER NOT NULL,
    PRIMARY KEY (review_id, blob)
);

CREATE TABLE IF NOT EXISTS git_review_presets (
    id TEXT PRIMARY KEY NOT NULL,
    root TEXT,                          -- NULL: every repository
    name TEXT NOT NULL,
    filter_json TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS git_review_repositories (
    root TEXT PRIMARY KEY NOT NULL,
    default_base TEXT,                  -- overrides the detected default branch
    generated_globs_json TEXT NOT NULL DEFAULT '[]',
    last_preset_id TEXT REFERENCES git_review_presets(id) ON DELETE SET NULL,
    updated_at INTEGER NOT NULL
);
-- Deleting a preset finds the repositories that had it as their last.
CREATE INDEX IF NOT EXISTS idx_git_review_repositories_preset
    ON git_review_repositories(last_preset_id) WHERE last_preset_id IS NOT NULL;

ALTER TABLE conversations ADD COLUMN review_id TEXT
    REFERENCES git_reviews(id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS idx_conversations_review_id ON conversations(review_id);

-- migration: 20261211130000_git_review_forge
-- Review's code hosts and linked change requests (docs/design/2026-12-11-review.md
-- §11.9): the hosts a person added, the pull or merge request a review is of,
-- and what an imported thread or a published comment needs beside the first
-- migration's tables. Reading (PR 8) and publishing (PR 9) share this file.
--
-- A host's token is never here: it lives in the keychain under
-- `git-review:forge:<host>`.

CREATE TABLE IF NOT EXISTS git_review_forge_hosts (
    host TEXT PRIMARY KEY NOT NULL,             -- github.com, gitlab.example.com
    kind TEXT NOT NULL CHECK (kind IN ('github', 'gitlab')),
    api_base TEXT NOT NULL,
    web_base TEXT NOT NULL,
    aliases_json TEXT NOT NULL DEFAULT '[]',    -- SSH host aliases
    username TEXT,                              -- from whoami
    read_only INTEGER NOT NULL DEFAULT 0 CHECK (read_only IN (0, 1)),
    added_at INTEGER NOT NULL,
    verified_at INTEGER
);

CREATE TABLE IF NOT EXISTS git_review_change_requests (
    review_id TEXT PRIMARY KEY NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    host TEXT NOT NULL REFERENCES git_review_forge_hosts(host),
    project TEXT NOT NULL,                      -- owner/repo or group/subgroup/project, lowercase
                                                -- (a forge reads a project's path without case)
    number INTEGER NOT NULL,
    last_seen_json TEXT NOT NULL,               -- the ChangeRequest last fetched
    validators_json TEXT NOT NULL DEFAULT '{}', -- ETags per endpoint, per call
    pending_review_json TEXT,                   -- forge ids of an unfinished submit
    synced_at INTEGER,
    UNIQUE (host, project, number)
);

ALTER TABLE git_review_discussions ADD COLUMN origin TEXT NOT NULL DEFAULT 'local'
    CHECK (origin IN ('local', 'forge'));
ALTER TABLE git_review_discussions ADD COLUMN forge_thread_id TEXT;
ALTER TABLE git_review_discussions ADD COLUMN forge_url TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_git_review_discussions_forge
    ON git_review_discussions(review_id, forge_thread_id) WHERE forge_thread_id IS NOT NULL;

ALTER TABLE git_review_comments ADD COLUMN forge_comment_id TEXT;
ALTER TABLE git_review_comments ADD COLUMN forge_author_json TEXT;
ALTER TABLE git_review_comments ADD COLUMN forge_url TEXT;          -- the comment's own address on the host
ALTER TABLE git_review_comments ADD COLUMN publish_state TEXT NOT NULL DEFAULT 'local'
    CHECK (publish_state IN ('local', 'pending', 'published', 'failed'));
ALTER TABLE git_review_comments ADD COLUMN publish_error TEXT;
-- The host's comment is in a discussion once. A sync that matched one wrongly
-- fails here instead of showing it twice.
CREATE UNIQUE INDEX IF NOT EXISTS idx_git_review_comments_forge
    ON git_review_comments(discussion_id, forge_comment_id) WHERE forge_comment_id IS NOT NULL;

-- migration: 20261212000000_code_tangents
-- A tangent whose source is a range of code, not a passage of a message.
--
-- A tangent is a conversation with `tangent_parent_id` set; the passage of a
-- message that started one is `tangent_selection`. A code tangent is the same
-- conversation, and this table is what says its source is code: the lines it
-- is about, as they read when it was asked. Every tangent that exists stays
-- valid and has no row here: no row means a passage of a message.
--
-- A tangent leaves with its conversation, so deleting the thread that holds it
-- (or the tangent) deletes the row. `path` is relative to `root`, the
-- repository the lines are from; `revision` is the commit they were read at,
-- and null means the working tree. `review_id` is the review a tangent was
-- asked in. A tangent made a conversation outlives its review, which then
-- reads as none (as `conversations.review_id` does), so a `review` surface does
-- not require one.
CREATE TABLE code_tangents (
    conversation_id TEXT PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    root TEXT NOT NULL,
    path TEXT NOT NULL,
    start_line INTEGER NOT NULL CHECK (start_line >= 1),
    line_count INTEGER NOT NULL CHECK (line_count >= 1),
    revision TEXT,
    excerpt TEXT NOT NULL,
    surface TEXT NOT NULL CHECK (surface IN ('explorer', 'review')),
    review_id TEXT REFERENCES git_reviews(id) ON DELETE SET NULL
);

-- The gutter of one file asks for exactly this: every tangent on (root, path).
CREATE INDEX idx_code_tangents_file ON code_tangents(root, path, start_line);

-- Deleting a review looks for the tangents asked in it.
CREATE INDEX idx_code_tangents_review ON code_tangents(review_id) WHERE review_id IS NOT NULL;

-- migration: 20261213120000_study_card_controls
-- Per-card suspension flag, unbounded multiple-choice index check, and
-- content-edit cleanup when an individual card is deleted.

ALTER TABLE study_cards
    ADD COLUMN suspended INTEGER NOT NULL DEFAULT 0 CHECK(suspended IN (0, 1));

-- Idempotently widen `correct_index` from BETWEEN 0 AND 7 to >= 0 (no arbitrary
-- 8-option ceiling; validated against `options.len()` at write time). Safe to
-- run before or after any migration that already performed the same widening.
PRAGMA writable_schema = ON;
UPDATE sqlite_schema
SET sql = replace(
    sql,
    'correct_index INTEGER NOT NULL CHECK(correct_index BETWEEN 0 AND 7)',
    'correct_index INTEGER NOT NULL CHECK(correct_index >= 0)'
)
WHERE type = 'table' AND name = 'study_cards';
PRAGMA writable_schema = RESET;

CREATE TRIGGER content_edits_leave_with_their_card
AFTER DELETE ON study_cards
BEGIN
    DELETE FROM content_edits WHERE kind='study.card' AND content_key=OLD.id;
END;

-- migration: 20261213160000_review_generalization
-- Domain-agnostic Review: per-review lens configuration and saved reusable lenses.
-- Existing rows get lens_json = NULL, which decodes to the default Auto lens.
ALTER TABLE git_reviews ADD COLUMN lens_json TEXT;

CREATE TABLE IF NOT EXISTS review_lenses (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('auto', 'general', 'code', 'editorial', 'research', 'contract', 'custom')),
    rubric TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL DEFAULT 0 CHECK (position >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

-- migration: 20261220120000_memory_hub
-- Memory Hub P1 schema (docs/design/2026-12-20-memory-hub.md §11).
--
-- A vault is a conversation space. Existing spaces default to 'personal'.
-- Hub grant ceilings deliberately exclude 'restricted' so restricted spaces
-- can never be granted to an external client at the schema layer as well as
-- in Rust domain types.

ALTER TABLE conversation_spaces
    ADD COLUMN sensitivity TEXT NOT NULL DEFAULT 'personal'
    CHECK (sensitivity IN ('public', 'personal', 'sensitive', 'restricted'));

CREATE TABLE IF NOT EXISTS hub_clients (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    token_digest BLOB NOT NULL UNIQUE CHECK (length(token_digest) = 32),
    created_at TEXT NOT NULL,
    revoked_at TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS hub_grants (
    client_id TEXT PRIMARY KEY REFERENCES hub_clients(id) ON DELETE CASCADE,
    read_vaults_json TEXT NOT NULL CHECK (json_valid(read_vaults_json)),
    read_ceiling TEXT CHECK (read_ceiling IS NULL OR read_ceiling IN ('public', 'personal', 'sensitive')),
    include_personal_memory INTEGER NOT NULL DEFAULT 0 CHECK (include_personal_memory IN (0, 1)),
    write_vaults_json TEXT NOT NULL CHECK (json_valid(write_vaults_json)),
    capabilities TEXT NOT NULL,
    auto_accept_pool_memory INTEGER NOT NULL DEFAULT 0 CHECK (auto_accept_pool_memory IN (0, 1))
) STRICT;

CREATE TABLE IF NOT EXISTS document_provenance (
    document_id TEXT PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    instance_id TEXT NOT NULL,
    client_id TEXT,
    trust TEXT NOT NULL CHECK (trust IN ('owner', 'client', 'untrusted')),
    observed_at TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS hub_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    client_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    outcome TEXT NOT NULL,
    result_ids_json TEXT NOT NULL CHECK (json_valid(result_ids_json)),
    latency_ms INTEGER NOT NULL CHECK (latency_ms >= 0)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_hub_audit_at ON hub_audit(at);
CREATE INDEX IF NOT EXISTS idx_hub_audit_client_at ON hub_audit(client_id, at);

-- Monotonic counter invalidated whenever document ownership, space membership,
-- or space sensitivity changes so cached vector deny/allow sets never serve
-- stale permissions.
CREATE TABLE IF NOT EXISTS hub_scope_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    generation INTEGER NOT NULL DEFAULT 0
) STRICT;

INSERT OR IGNORE INTO hub_scope_state (id, generation) VALUES (1, 0);

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_documents_ai
AFTER INSERT ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_documents_ad
AFTER DELETE ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_documents_au_owner
AFTER UPDATE OF owner_conversation_id ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_memberships_ai
AFTER INSERT ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_memberships_ad
AFTER DELETE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_memberships_au
AFTER UPDATE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_spaces_au_sensitivity
AFTER UPDATE OF sensitivity ON conversation_spaces
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_spaces_ad
AFTER DELETE ON conversation_spaces
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

-- migration: 20261220140000_memory_hub_uplink
-- Memory Hub P2: staged blob uploads & spoke uplink configuration
-- (docs/design/2026-12-20-memory-hub.md §8, §10, §11).

CREATE TABLE IF NOT EXISTS hub_staged_blobs (
    client_id TEXT NOT NULL REFERENCES hub_clients(id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    uploaded_at TEXT NOT NULL,
    PRIMARY KEY (client_id, sha256)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_hub_staged_blobs_uploaded_at
    ON hub_staged_blobs(uploaded_at);

-- Spaces whose newly imported documents automatically enqueue `hub.uplink`
-- when this instance runs in `spoke` mode.
CREATE TABLE IF NOT EXISTS hub_uplink_spaces (
    space_id TEXT PRIMARY KEY REFERENCES conversation_spaces(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    updated_at TEXT NOT NULL
) STRICT;

-- Singleton instance role / spoke uplink settings stored in SQLite so P2
-- requires no breaking changes to existing Tauri/Specta settings DTOs.
CREATE TABLE IF NOT EXISTS hub_spoke_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    role TEXT NOT NULL DEFAULT 'hub' CHECK (role IN ('hub', 'spoke')),
    hub_url TEXT,
    credential_ref TEXT,
    updated_at TEXT NOT NULL
) STRICT;

INSERT OR IGNORE INTO hub_spoke_settings (id, role, hub_url, credential_ref, updated_at)
VALUES (1, 'hub', NULL, NULL, '1970-01-01T00:00:00Z');

-- migration: 20261220160000_memory_hub_proposals
-- Memory Hub P3: memory proposal review queue and spoke memory forwarding
-- (docs/design/2026-12-20-memory-hub.md §7.1, §10, §11).

CREATE TABLE IF NOT EXISTS hub_proposals (
    id TEXT PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES hub_clients(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    provenance_json TEXT NOT NULL,
    evidence_trust TEXT NOT NULL CHECK (evidence_trust IN ('owner', 'client', 'untrusted')),
    state TEXT NOT NULL CHECK (state IN ('pending', 'accepted', 'rejected')),
    created_at TEXT NOT NULL,
    decided_at TEXT,
    UNIQUE (client_id, operation_id)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_hub_proposals_state_created
    ON hub_proposals(state, created_at DESC, id);

ALTER TABLE hub_spoke_settings
    ADD COLUMN memory_forwarding TEXT NOT NULL DEFAULT 'off'
    CHECK (memory_forwarding IN ('off', 'propose_to_hub'));

-- migration: 20261220180000_memory_hub_pull_sync
-- Memory Hub P3.5: resumable hub -> local pull sync state and relational
-- memory idempotency ledger (docs/design/2026-12-20-memory-hub.md §10).

CREATE TABLE IF NOT EXISTS hub_pull_sync_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    hub_url TEXT,
    hub_instance_id TEXT,
    state TEXT NOT NULL DEFAULT 'idle'
        CHECK (state IN ('idle', 'running', 'completed', 'failed')),
    doc_cursor TEXT,
    docs_complete INTEGER NOT NULL DEFAULT 0 CHECK (docs_complete IN (0, 1)),
    memory_cursor TEXT,
    memories_complete INTEGER NOT NULL DEFAULT 0 CHECK (memories_complete IN (0, 1)),
    disconnect_on_complete INTEGER NOT NULL DEFAULT 0 CHECK (disconnect_on_complete IN (0, 1)),
    docs_synced INTEGER NOT NULL DEFAULT 0 CHECK (docs_synced >= 0),
    docs_deduped INTEGER NOT NULL DEFAULT 0 CHECK (docs_deduped >= 0),
    memories_synced INTEGER NOT NULL DEFAULT 0 CHECK (memories_synced >= 0),
    memories_deduped INTEGER NOT NULL DEFAULT 0 CHECK (memories_deduped >= 0),
    last_error TEXT,
    started_at TEXT,
    updated_at TEXT NOT NULL,
    completed_at TEXT
) STRICT;

INSERT OR IGNORE INTO hub_pull_sync_state (
    id, state, docs_complete, memories_complete, disconnect_on_complete,
    docs_synced, docs_deduped, memories_synced, memories_deduped, updated_at
) VALUES (
    1, 'idle', 0, 0, 0, 0, 0, 0, 0, '1970-01-01T00:00:00Z'
);

-- Relational idempotency ledger mapping each (hub_instance_id, remote_memory_id)
-- to its local `conversation_memory_items.id`, so replays and remote revisions
-- update in place with zero duplicate rows.
CREATE TABLE IF NOT EXISTS hub_pulled_memories (
    hub_instance_id TEXT NOT NULL,
    remote_memory_id TEXT NOT NULL,
    local_memory_id TEXT NOT NULL REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    last_synced_at TEXT NOT NULL,
    PRIMARY KEY (hub_instance_id, remote_memory_id)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_hub_pulled_memories_local
    ON hub_pulled_memories(local_memory_id);

-- migration: 20261220200000_memory_hub_uplink_vault_map
-- Map local auto-uplink spaces to an optional remote Memory Hub vault ID.
ALTER TABLE hub_uplink_spaces
    ADD COLUMN remote_vault_id TEXT;

-- migration: 20261220220000_memory_hub_sync_origins
-- Tracks hub-originated memory operations for exact round-trip idempotency,
-- spoke-forwarded memories so pull sync never matches unrelated facts by text,
-- and pre-forget scopes for shareable memories so tombstones never leak
-- private `conversation`/`folder`/`course` items or `personal` items when
-- `include_personal_memory = false`.

CREATE TABLE IF NOT EXISTS hub_memory_origins (
    item_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    client_id TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_hub_memory_origins_client_op
    ON hub_memory_origins(client_id, operation_id);

CREATE TABLE IF NOT EXISTS hub_forwarded_memories (
    local_memory_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    remote_memory_id TEXT,
    forwarded_at TEXT NOT NULL
);

-- Deliberately NO foreign-key CASCADE onto `conversation_memory_items(id)` so
-- hard deletions, message edits, rebuilds, and conversation deletes never erase
-- tombstones before spokes pull them. `source_space_id` preserves the owning
-- conversation's space for `personal` tombstones so sensitivity ceilings still
-- gate metadata visibility after forget/delete.
CREATE TABLE IF NOT EXISTS hub_memory_tombstones (
    item_id TEXT NOT NULL,
    scope_kind TEXT NOT NULL CHECK (scope_kind IN ('personal', 'space')),
    scope_key TEXT NOT NULL DEFAULT '',
    source_space_id TEXT,
    origin_client_id TEXT,
    origin_operation_id TEXT,
    tombstoned_at TEXT NOT NULL,
    PRIMARY KEY (item_id, scope_kind, scope_key),
    CHECK (
        (scope_kind = 'personal' AND scope_key = '')
        OR (scope_kind = 'space' AND scope_key <> '')
    )
);

CREATE INDEX IF NOT EXISTS idx_hub_memory_tombstones_ts
    ON hub_memory_tombstones(tombstoned_at, item_id);

-- Capture tombstones whenever a shareable memory item is hard-deleted directly
-- (message edits, memory rebuilds, explicit DELETE).
CREATE TRIGGER IF NOT EXISTS trg_hub_memory_tombstone_on_item_delete
BEFORE DELETE ON conversation_memory_items
BEGIN
    INSERT OR REPLACE INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        OLD.id,
        CASE WHEN a.scope_kind = 'personal' THEN 'personal' ELSE 'space' END,
        CASE
            WHEN a.scope_kind = 'personal' THEN ''
            WHEN a.scope_kind = 'space' THEN TRIM(a.scope_key)
            ELSE TRIM(c.space_id)
        END,
        c.space_id,
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversations c
    LEFT JOIN conversation_memory_attributes a ON a.item_id = OLD.id
    LEFT JOIN hub_memory_origins o ON o.item_id = OLD.id
    WHERE c.id = OLD.conversation_id
      AND COALESCE(a.forgotten, 0) = 0
      AND (
          a.scope_kind = 'personal'
          OR (a.scope_kind = 'space' AND a.scope_key IS NOT NULL AND TRIM(a.scope_key) <> '')
          OR (
              a.scope_kind IS NULL
              AND OLD.kind IN ('user_fact', 'preference', 'goal')
              AND c.explorer_root IS NULL
              AND c.program_id IS NULL
              AND c.review_id IS NULL
              AND TRIM(c.space_id) <> ''
          )
      );
END;

-- Capture tombstones before deleting a conversation (SQLite FK cascades do not
-- fire child BEFORE DELETE triggers on `conversation_memory_items`).
CREATE TRIGGER IF NOT EXISTS trg_hub_memory_tombstone_on_conv_delete
BEFORE DELETE ON conversations
BEGIN
    INSERT OR REPLACE INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        i.id,
        CASE WHEN a.scope_kind = 'personal' THEN 'personal' ELSE 'space' END,
        CASE
            WHEN a.scope_kind = 'personal' THEN ''
            WHEN a.scope_kind = 'space' THEN TRIM(a.scope_key)
            ELSE TRIM(OLD.space_id)
        END,
        OLD.space_id,
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversation_memory_items i
    LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id
    LEFT JOIN hub_memory_origins o ON o.item_id = i.id
    WHERE i.conversation_id = OLD.id
      AND COALESCE(a.forgotten, 0) = 0
      AND (
          a.scope_kind = 'personal'
          OR (a.scope_kind = 'space' AND a.scope_key IS NOT NULL AND TRIM(a.scope_key) <> '')
          OR (
              a.scope_kind IS NULL
              AND i.kind IN ('user_fact', 'preference', 'goal')
              AND OLD.explorer_root IS NULL
              AND OLD.program_id IS NULL
              AND OLD.review_id IS NULL
              AND TRIM(OLD.space_id) <> ''
          )
      );
END;

-- Track remote revision/tombstone ownership and origin on spoke pull mappings
-- so local forgets/corrections are never undone and scope-revocation pruning
-- never touches locally authored `spoke_forwarded` memories.
ALTER TABLE hub_pulled_memories ADD COLUMN last_remote_updated_at TEXT;
ALTER TABLE hub_pulled_memories ADD COLUMN tombstoned_by_hub INTEGER NOT NULL DEFAULT 0;
ALTER TABLE hub_pulled_memories ADD COLUMN origin TEXT NOT NULL DEFAULT 'hub'
    CHECK (origin IN ('hub', 'spoke_forwarded'));
ALTER TABLE hub_pulled_memories ADD COLUMN remote_scope_kind TEXT NOT NULL DEFAULT 'space'
    CHECK (remote_scope_kind IN ('personal', 'space'));
ALTER TABLE hub_pulled_memories ADD COLUMN remote_vault_id TEXT;

-- Explicit opt-in for plain `http://` to non-loopback hubs (trusted LAN / proxy).
ALTER TABLE hub_spoke_settings ADD COLUMN allow_insecure_http INTEGER NOT NULL DEFAULT 0;

-- migration: 20261221000000_memory_hub_sync_hardening
-- Memory Hub sync hardening:
-- 1. Persist `last_scope_fingerprint` on `hub_pull_sync_state` so any change to
--    the caller's visible scope (new vault grant, personal memory toggled on,
--    lowered space sensitivity, or re-granted vault) automatically resets
--    incremental cursors and pulls newly visible older documents & memories.
-- 2. Persist `proposal_id` on `hub_forwarded_memories` so forgetting or
--    correcting a locally forwarded memory while its hub proposal is still
--    pending withdraws/revises it instead of dropping the forget or creating
--    duplicates.
-- 3. Touch `documents.updated_at` whenever a document is linked to a space so
--    `(updated_at, id)` manifest sync immediately picks up older documents
--    added to an already-granted vault.

ALTER TABLE hub_pull_sync_state ADD COLUMN last_scope_fingerprint TEXT;
ALTER TABLE hub_forwarded_memories ADD COLUMN proposal_id TEXT;

CREATE TRIGGER IF NOT EXISTS trg_hub_doc_space_touch_updated_at
AFTER INSERT ON document_space_memberships
BEGIN
    UPDATE documents
    SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    WHERE id = NEW.document_id;
END;

-- migration: 20261221120000_memory_hub_sync_seq
-- Replace fragile text-timestamp sync pagination with a monotonic integer
-- `sync_seq` counter driven by SQLite write-transaction triggers, separate from
-- `hub_scope_state.generation` (which invalidates the hub search filter cache).
--
-- Eliminates:
-- 1. Mixed timestamp format ordering bugs (`T` vs space on the same day, e.g.
--    `2026-12-21T08:40:00.000Z` vs SQLite `CURRENT_TIMESTAMP` `2026-12-21 08:41:00`).
-- 2. Commit-order races when timestamps were sampled before acquiring the write lock.
-- 3. Missed visibility transitions when documents leave restricted spaces, when
--    ungranted or source spaces change sensitivity, when conversations move spaces
--    or become non-space chats, or when `default_vault_sensitivity` changes.
-- 4. Unnecessary search-cache invalidations on memory writes, status updates,
--    and conversation moves (`sync_seq` has its own counter column).

DROP TRIGGER IF EXISTS trg_hub_doc_space_touch_updated_at;

ALTER TABLE hub_scope_state ADD COLUMN default_sensitivity TEXT;
ALTER TABLE hub_scope_state ADD COLUMN sync_seq INTEGER NOT NULL DEFAULT 0;

ALTER TABLE documents ADD COLUMN sync_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversation_memory_items ADD COLUMN sync_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE hub_memory_tombstones ADD COLUMN sync_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE hub_memory_tombstones ADD COLUMN source_sensitivity TEXT;

UPDATE hub_memory_tombstones
SET source_sensitivity = (
    SELECT cs.sensitivity FROM conversation_spaces cs
    WHERE cs.id = hub_memory_tombstones.source_space_id
)
WHERE source_sensitivity IS NULL AND source_space_id IS NOT NULL;

UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
UPDATE documents
SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
WHERE sync_seq = 0;
UPDATE conversation_memory_items
SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
WHERE sync_seq = 0;
UPDATE hub_memory_tombstones
SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
WHERE sync_seq = 0;

CREATE INDEX IF NOT EXISTS idx_documents_sync_seq
    ON documents(sync_seq, id);
CREATE INDEX IF NOT EXISTS idx_memory_items_sync_seq
    ON conversation_memory_items(sync_seq, id);
CREATE INDEX IF NOT EXISTS idx_hub_memory_tombstones_sync_seq
    ON hub_memory_tombstones(sync_seq, item_id);

-- Document lifecycle & metadata triggers (column-targeted to avoid self-recursion).
CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_documents_ai
AFTER INSERT ON documents
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_documents_au
AFTER UPDATE OF checksum, file_name, mime_type, canonical_url, size_bytes, owner_conversation_id, status ON documents
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

-- Space membership transitions (adding, removing from a restricted space, or moving).
CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memberships_ai
AFTER INSERT ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.document_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memberships_ad
AFTER DELETE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = OLD.document_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memberships_au
AFTER UPDATE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id IN (OLD.document_id, NEW.document_id);
END;

-- Space sensitivity / name changes affect all documents in that space AND all
-- memories scoped to or originating from that space (including personal
-- memories gated by their source conversation's space sensitivity).
CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_spaces_au
AFTER UPDATE OF sensitivity, name ON conversation_spaces
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id IN (SELECT document_id FROM document_space_memberships WHERE space_id = NEW.id);
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id IN (SELECT id FROM conversations WHERE space_id = NEW.id)
       OR id IN (
           SELECT item_id FROM conversation_memory_attributes
           WHERE scope_kind = 'space' AND scope_key = NEW.id
       );
    UPDATE hub_memory_tombstones
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE (scope_kind = 'space' AND scope_key = NEW.id)
       OR (scope_kind = 'personal' AND source_space_id = NEW.id);
END;

-- Raising a space's sensitivity can hide `personal` memories whose source
-- conversation lives in that space without changing any client's
-- `accessible_vaults` (especially when the space is ungranted). Record a
-- tombstone with `source_sensitivity = OLD.sensitivity` (preserving any lower
-- prior rank) so every spoke that could previously see the memory prunes it,
-- while clients with a lower ceiling than `OLD.sensitivity` never learn of it.
CREATE TRIGGER IF NOT EXISTS trg_hub_memory_tombstone_on_space_sensitivity_raise
AFTER UPDATE OF sensitivity ON conversation_spaces
WHEN (
    CASE NEW.sensitivity
        WHEN 'public' THEN 0
        WHEN 'personal' THEN 1
        WHEN 'sensitive' THEN 2
        WHEN 'restricted' THEN 3
        ELSE 3
    END
    >
    CASE OLD.sensitivity
        WHEN 'public' THEN 0
        WHEN 'personal' THEN 1
        WHEN 'sensitive' THEN 2
        WHEN 'restricted' THEN 3
        ELSE 3
    END
)
BEGIN
    INSERT INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, source_sensitivity,
         origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        i.id,
        'personal',
        '',
        NEW.id,
        OLD.sensitivity,
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversation_memory_items i
    JOIN conversations c ON c.id = i.conversation_id
    JOIN conversation_memory_attributes a ON a.item_id = i.id
    LEFT JOIN hub_memory_origins o ON o.item_id = i.id
    WHERE c.space_id = NEW.id
      AND a.scope_kind = 'personal'
      AND COALESCE(a.forgotten, 0) = 0
    ON CONFLICT(item_id, scope_kind, scope_key) DO UPDATE SET
        source_space_id = excluded.source_space_id,
        source_sensitivity = CASE
            WHEN hub_memory_tombstones.source_sensitivity IS NULL THEN excluded.source_sensitivity
            WHEN (
                CASE excluded.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
                <
                CASE hub_memory_tombstones.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
            ) THEN excluded.source_sensitivity
            ELSE hub_memory_tombstones.source_sensitivity
        END,
        origin_client_id = COALESCE(excluded.origin_client_id, hub_memory_tombstones.origin_client_id),
        origin_operation_id = COALESCE(excluded.origin_operation_id, hub_memory_tombstones.origin_operation_id),
        tombstoned_at = excluded.tombstoned_at;
END;

-- Memory item, attribute, readiness, conversation-move, and tombstone triggers.
CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_items_ai
AFTER INSERT ON conversation_memory_items
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_items_au
AFTER UPDATE OF kind, label, state, updated_at ON conversation_memory_items
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_attrs_ai
AFTER INSERT ON conversation_memory_attributes
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.item_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_attrs_au
AFTER UPDATE OF scope_kind, scope_key, valid_from, valid_until, verified_at, forgotten ON conversation_memory_attributes
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.item_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_state_ai
AFTER INSERT ON conversation_memory_state
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id = NEW.conversation_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_memory_state_au
AFTER UPDATE OF validity ON conversation_memory_state
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id = NEW.conversation_id;
END;

-- Moving a conversation to another space or converting it to an explorer/
-- course/review chat can both reveal items to new clients (handled by bumping
-- `sync_seq`) AND hide previously visible items from clients that lost access
-- (handled by recording tombstones for the old space / old source sensitivity).
CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_conversations_au
AFTER UPDATE OF space_id, explorer_root, program_id, review_id ON conversations
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id = NEW.id;

    -- Implicit space memories (`a.scope_kind IS NULL`) that were visible in
    -- `OLD.space_id` when the conversation leaves `OLD.space_id` or stops being
    -- a plain space chat. Clients that still see the item in `NEW.space_id`
    -- suppress the tombstone via `NOT EXISTS (live arm)`.
    INSERT INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, source_sensitivity,
         origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        i.id,
        'space',
        TRIM(OLD.space_id),
        OLD.space_id,
        (SELECT cs.sensitivity FROM conversation_spaces cs WHERE cs.id = OLD.space_id),
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversation_memory_items i
    LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id
    LEFT JOIN hub_memory_origins o ON o.item_id = i.id
    WHERE i.conversation_id = NEW.id
      AND COALESCE(a.forgotten, 0) = 0
      AND a.scope_kind IS NULL
      AND i.kind IN ('user_fact', 'preference', 'goal')
      AND OLD.explorer_root IS NULL
      AND OLD.program_id IS NULL
      AND OLD.review_id IS NULL
      AND TRIM(OLD.space_id) <> ''
      AND (
          NEW.space_id IS NOT OLD.space_id
          OR NEW.explorer_root IS NOT NULL
          OR NEW.program_id IS NOT NULL
          OR NEW.review_id IS NOT NULL
      )
    ON CONFLICT(item_id, scope_kind, scope_key) DO UPDATE SET
        source_space_id = excluded.source_space_id,
        source_sensitivity = COALESCE(excluded.source_sensitivity, hub_memory_tombstones.source_sensitivity),
        origin_client_id = COALESCE(excluded.origin_client_id, hub_memory_tombstones.origin_client_id),
        origin_operation_id = COALESCE(excluded.origin_operation_id, hub_memory_tombstones.origin_operation_id),
        tombstoned_at = excluded.tombstoned_at;

    -- Personal memories (`a.scope_kind = 'personal'`) whose source conversation
    -- moves into a strictly higher-sensitivity (or missing) space.
    INSERT INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, source_sensitivity,
         origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        i.id,
        'personal',
        '',
        OLD.space_id,
        cs_old.sensitivity,
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversation_memory_items i
    JOIN conversation_memory_attributes a ON a.item_id = i.id
    JOIN conversation_spaces cs_old ON cs_old.id = OLD.space_id
    LEFT JOIN conversation_spaces cs_new ON cs_new.id = NEW.space_id
    LEFT JOIN hub_memory_origins o ON o.item_id = i.id
    WHERE i.conversation_id = NEW.id
      AND NEW.space_id IS NOT OLD.space_id
      AND a.scope_kind = 'personal'
      AND COALESCE(a.forgotten, 0) = 0
      AND (
          CASE cs_new.sensitivity
              WHEN 'public' THEN 0
              WHEN 'personal' THEN 1
              WHEN 'sensitive' THEN 2
              WHEN 'restricted' THEN 3
              ELSE 3
          END
          >
          CASE cs_old.sensitivity
              WHEN 'public' THEN 0
              WHEN 'personal' THEN 1
              WHEN 'sensitive' THEN 2
              WHEN 'restricted' THEN 3
              ELSE 3
          END
      )
    ON CONFLICT(item_id, scope_kind, scope_key) DO UPDATE SET
        source_space_id = excluded.source_space_id,
        source_sensitivity = CASE
            WHEN hub_memory_tombstones.source_sensitivity IS NULL THEN excluded.source_sensitivity
            WHEN (
                CASE excluded.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
                <
                CASE hub_memory_tombstones.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
            ) THEN excluded.source_sensitivity
            ELSE hub_memory_tombstones.source_sensitivity
        END,
        origin_client_id = COALESCE(excluded.origin_client_id, hub_memory_tombstones.origin_client_id),
        origin_operation_id = COALESCE(excluded.origin_operation_id, hub_memory_tombstones.origin_operation_id),
        tombstoned_at = excluded.tombstoned_at;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_tombstones_ai
AFTER INSERT ON hub_memory_tombstones
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE hub_memory_tombstones
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1),
        source_sensitivity = COALESCE(
            NEW.source_sensitivity,
            (SELECT cs.sensitivity FROM conversation_spaces cs WHERE cs.id = NEW.source_space_id)
        )
    WHERE item_id = NEW.item_id
      AND scope_kind = NEW.scope_kind
      AND scope_key = NEW.scope_key;
END;

CREATE TRIGGER IF NOT EXISTS trg_hub_sync_seq_tombstones_au
AFTER UPDATE OF tombstoned_at, scope_kind, scope_key, source_space_id ON hub_memory_tombstones
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE hub_memory_tombstones
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE item_id = NEW.item_id
      AND scope_kind = NEW.scope_kind
      AND scope_key = NEW.scope_key;
END;

-- migration: 20261222180000_watched_files
-- What each file in a watched folder became when it was last read, so a folder
-- is only imported once and a later start reads just what is new in it.
CREATE TABLE watched_files (
    path TEXT PRIMARY KEY,
    size_bytes INTEGER NOT NULL,
    modified_ms INTEGER NOT NULL,
    -- NULL when the file held nothing that could be indexed. Deliberately not a
    -- foreign key: a document the user removes from the library must stay on
    -- record here, or the next pass would import its file again.
    document_id TEXT
) WITHOUT ROWID;

-- migration: 20261223000000_hub_tombstone_preserve_source_sensitivity
-- Recreate the hub memory tombstone BEFORE DELETE triggers so hard-deleting
-- an item or conversation after raising a space's sensitivity (e.g.
-- `personal -> restricted`) or moving a conversation preserves any existing
-- lower-ranked (more permissive) `source_sensitivity` instead of clobbering it
-- via `INSERT OR REPLACE` without `source_sensitivity`.
--
-- Without this fix, `INSERT OR REPLACE` dropped the previously recorded
-- `'personal'` `source_sensitivity`, causing `trg_hub_sync_seq_tombstones_ai`
-- to backfill the space's current `'restricted'` sensitivity and permanently
-- hide the deletion tombstone from `personal`-ceiling spokes.

DROP TRIGGER IF EXISTS trg_hub_memory_tombstone_on_item_delete;
DROP TRIGGER IF EXISTS trg_hub_memory_tombstone_on_conv_delete;

CREATE TRIGGER trg_hub_memory_tombstone_on_item_delete
BEFORE DELETE ON conversation_memory_items
BEGIN
    INSERT INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, source_sensitivity,
         origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        OLD.id,
        CASE WHEN a.scope_kind = 'personal' THEN 'personal' ELSE 'space' END,
        CASE
            WHEN a.scope_kind = 'personal' THEN ''
            WHEN a.scope_kind = 'space' THEN TRIM(a.scope_key)
            ELSE TRIM(c.space_id)
        END,
        c.space_id,
        (SELECT cs.sensitivity FROM conversation_spaces cs WHERE cs.id = c.space_id),
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversations c
    LEFT JOIN conversation_memory_attributes a ON a.item_id = OLD.id
    LEFT JOIN hub_memory_origins o ON o.item_id = OLD.id
    WHERE c.id = OLD.conversation_id
      AND COALESCE(a.forgotten, 0) = 0
      AND (
          a.scope_kind = 'personal'
          OR (a.scope_kind = 'space' AND a.scope_key IS NOT NULL AND TRIM(a.scope_key) <> '')
          OR (
              a.scope_kind IS NULL
              AND OLD.kind IN ('user_fact', 'preference', 'goal')
              AND c.explorer_root IS NULL
              AND c.program_id IS NULL
              AND c.review_id IS NULL
              AND TRIM(c.space_id) <> ''
          )
      )
    ON CONFLICT(item_id, scope_kind, scope_key) DO UPDATE SET
        source_space_id = COALESCE(excluded.source_space_id, hub_memory_tombstones.source_space_id),
        source_sensitivity = CASE
            WHEN hub_memory_tombstones.source_sensitivity IS NULL THEN excluded.source_sensitivity
            WHEN excluded.source_sensitivity IS NULL THEN hub_memory_tombstones.source_sensitivity
            WHEN (
                CASE excluded.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
                <
                CASE hub_memory_tombstones.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
            ) THEN excluded.source_sensitivity
            ELSE hub_memory_tombstones.source_sensitivity
        END,
        origin_client_id = COALESCE(excluded.origin_client_id, hub_memory_tombstones.origin_client_id),
        origin_operation_id = COALESCE(excluded.origin_operation_id, hub_memory_tombstones.origin_operation_id),
        tombstoned_at = excluded.tombstoned_at;
END;

CREATE TRIGGER trg_hub_memory_tombstone_on_conv_delete
BEFORE DELETE ON conversations
BEGIN
    INSERT INTO hub_memory_tombstones
        (item_id, scope_kind, scope_key, source_space_id, source_sensitivity,
         origin_client_id, origin_operation_id, tombstoned_at)
    SELECT
        i.id,
        CASE WHEN a.scope_kind = 'personal' THEN 'personal' ELSE 'space' END,
        CASE
            WHEN a.scope_kind = 'personal' THEN ''
            WHEN a.scope_kind = 'space' THEN TRIM(a.scope_key)
            ELSE TRIM(OLD.space_id)
        END,
        OLD.space_id,
        (SELECT cs.sensitivity FROM conversation_spaces cs WHERE cs.id = OLD.space_id),
        o.client_id,
        o.operation_id,
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM conversation_memory_items i
    LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id
    LEFT JOIN hub_memory_origins o ON o.item_id = i.id
    WHERE i.conversation_id = OLD.id
      AND COALESCE(a.forgotten, 0) = 0
      AND (
          a.scope_kind = 'personal'
          OR (a.scope_kind = 'space' AND a.scope_key IS NOT NULL AND TRIM(a.scope_key) <> '')
          OR (
              a.scope_kind IS NULL
              AND i.kind IN ('user_fact', 'preference', 'goal')
              AND OLD.explorer_root IS NULL
              AND OLD.program_id IS NULL
              AND OLD.review_id IS NULL
              AND TRIM(OLD.space_id) <> ''
          )
      )
    ON CONFLICT(item_id, scope_kind, scope_key) DO UPDATE SET
        source_space_id = COALESCE(excluded.source_space_id, hub_memory_tombstones.source_space_id),
        source_sensitivity = CASE
            WHEN hub_memory_tombstones.source_sensitivity IS NULL THEN excluded.source_sensitivity
            WHEN excluded.source_sensitivity IS NULL THEN hub_memory_tombstones.source_sensitivity
            WHEN (
                CASE excluded.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
                <
                CASE hub_memory_tombstones.source_sensitivity
                    WHEN 'public' THEN 0
                    WHEN 'personal' THEN 1
                    WHEN 'sensitive' THEN 2
                    WHEN 'restricted' THEN 3
                    ELSE 3
                END
            ) THEN excluded.source_sensitivity
            ELSE hub_memory_tombstones.source_sensitivity
        END,
        origin_client_id = COALESCE(excluded.origin_client_id, hub_memory_tombstones.origin_client_id),
        origin_operation_id = COALESCE(excluded.origin_operation_id, hub_memory_tombstones.origin_operation_id),
        tombstoned_at = excluded.tombstoned_at;
END;

-- migration: 20261223180000_memory_control_plane
-- Memory Workspace & Memory Hub Control Plane schema extensions.
--
-- 1. Marks synthetic ledger anchor conversations (`hub_inbox:*`, `manual_memory:*`)
--    explicitly so Chat conversation listings exclude them.
-- 2. Adds a keyset index on `conversation_memory_items(created_at DESC, id DESC)`
--    for unbounded global Memory Workspace browsing without OFFSET scans, and one
--    on `superseded_by` for walking a memory's history.
-- 3. Persists in-app Memory Hub HTTP host settings with a scope-generation trigger
--    on `default_vault_sensitivity` so cached vector deny-sets invalidate immediately.
-- 4. Records the scope a memory had when it was forgotten, so restoring it returns to
--    exactly that audience. An 'inherited' scope keeps the space its chat shared it
--    with, so a chat moved since then does not carry the memory to a new audience.
--    NULL means unknown (forgotten before this migration, or by
--    `trg_memory_suppression_evidence`), and such an item is restored as private.
-- 5. Records when the Hub withdrew a pulled memory, also when the user had already
--    forgotten the local copy, so a local restore cannot bring it back.

ALTER TABLE conversations
    ADD COLUMN is_system_ledger INTEGER NOT NULL DEFAULT 0
    CHECK (is_system_ledger IN (0, 1));

UPDATE conversations
SET is_system_ledger = 1
WHERE id LIKE 'hub\_inbox:%' ESCAPE '\' OR id LIKE 'manual\_memory:%' ESCAPE '\';

CREATE INDEX IF NOT EXISTS idx_memory_items_catalog
    ON conversation_memory_items(created_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_memory_items_superseded_by
    ON conversation_memory_items(superseded_by) WHERE superseded_by IS NOT NULL;

CREATE TABLE IF NOT EXISTS hub_host_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    auto_start INTEGER NOT NULL DEFAULT 0 CHECK (auto_start IN (0, 1)),
    bind_addr TEXT NOT NULL DEFAULT '127.0.0.1:7420',
    allow_hosts_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allow_hosts_json)),
    allow_origins_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allow_origins_json)),
    default_vault_sensitivity TEXT NOT NULL DEFAULT 'personal'
        CHECK (default_vault_sensitivity IN ('public', 'personal', 'sensitive', 'restricted')),
    updated_at TEXT NOT NULL
) STRICT;

INSERT OR IGNORE INTO hub_host_settings (
    id, enabled, auto_start, bind_addr, allow_hosts_json, allow_origins_json,
    default_vault_sensitivity, updated_at
) VALUES (
    1, 0, 0, '127.0.0.1:7420', '[]', '[]', 'personal', '1970-01-01T00:00:00Z'
);

CREATE TRIGGER IF NOT EXISTS trg_hub_scope_host_settings_au_default_sensitivity
AFTER UPDATE OF default_vault_sensitivity ON hub_host_settings
WHEN OLD.default_vault_sensitivity IS NOT NEW.default_vault_sensitivity
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

ALTER TABLE conversation_memory_attributes
    ADD COLUMN forgotten_scope_kind TEXT
    CHECK (forgotten_scope_kind IN
        ('inherited', 'conversation', 'space', 'folder', 'course', 'personal'));
ALTER TABLE conversation_memory_attributes
    ADD COLUMN forgotten_scope_key TEXT;

ALTER TABLE hub_pulled_memories
    ADD COLUMN withdrawn_by_hub INTEGER NOT NULL DEFAULT 0
    CHECK (withdrawn_by_hub IN (0, 1));

UPDATE hub_pulled_memories SET withdrawn_by_hub = 1 WHERE tombstoned_by_hub = 1;

-- migration: 20261223190000_memory_forget_requested_here
-- Records that this device asked the Hub to forget a memory it had pulled.
--
-- When the Hub agrees, the memory comes back in the next sync as forgotten, just
-- as it does when somebody else removes it there. Only the second is a withdrawal:
-- after the first, the user can still restore the copy they forgot themselves.
ALTER TABLE hub_pulled_memories
    ADD COLUMN forget_requested_here INTEGER NOT NULL DEFAULT 0
    CHECK (forget_requested_here IN (0, 1));

-- migration: 20261225120000_memory_forgotten_level
-- Records how sensitive a memory's space was when the memory was forgotten.
--
-- Lowering a space's level asks about the memories in use there, not the forgotten
-- ones. Restored afterwards, one of those would reach clients nobody was asked about,
-- so a restore compares the level now with this one. NULL means unknown, and such an
-- item is restored as private.
ALTER TABLE conversation_memory_attributes
    ADD COLUMN forgotten_space_level TEXT;

-- migration: 20261226000000_foreign_key_indexes
-- Hot foreign-key indexes and the orphaned `web_assets` table.

-- 1. Index the hottest unindexed foreign-key columns (used by `ON DELETE CASCADE`
-- / `SET NULL` maintenance and frequent joins).
CREATE INDEX IF NOT EXISTS idx_conversation_memory_items_superseded_by
    ON conversation_memory_items(superseded_by);

CREATE INDEX IF NOT EXISTS idx_learning_lesson_reviews_job_id
    ON learning_lesson_reviews(job_id);

CREATE INDEX IF NOT EXISTS idx_conversations_lesson_id
    ON conversations(lesson_id);

CREATE INDEX IF NOT EXISTS idx_explorer_folders_last_thread_id
    ON explorer_folders(last_thread_id);

CREATE INDEX IF NOT EXISTS idx_explorer_folders_space_id
    ON explorer_folders(space_id);

CREATE INDEX IF NOT EXISTS idx_custom_collections_parent_id
    ON custom_collections(parent_id);

CREATE INDEX IF NOT EXISTS idx_content_edits_reverts_edit_id
    ON content_edits(reverts_edit_id);

CREATE INDEX IF NOT EXISTS idx_tutor_card_askings_card_id
    ON tutor_card_askings(card_id);

-- 2. Drop orphaned `web_assets` table (unreferenced in application code;
-- dropping the table also drops its `idx_web_assets_*` indexes).
DROP TABLE IF EXISTS web_assets;

-- migration: 20261228130000_drop_watch_folders
-- The watched folders are the ones listed in the settings, and what their files
-- became is in `watched_files`. The app never wrote to this table.
DROP TABLE watch_folders;

-- migration: 20261228140000_watched_files_document_index
-- An edited file looks up which other files became the same document.
CREATE INDEX idx_watched_files_document_id ON watched_files(document_id);

-- migration: 20261229090000_one_copy_of_passage_text
-- A passage's text was stored four times: `content`, `contextualized_content`
-- (the prefix and the same text again) and a copy inside each search index.
-- With two copies in one row, a passage of ordinary length filled a 4 KB page
-- alone and left almost half of it empty. Now `text_chunks` holds the text once
-- and the indexes hold only their words. In a library of 2,000 notes that is a
-- third less file and two fifths less time for a keyword search, which used to
-- read its own copy of every matching passage only to learn the passage's id.

DROP TRIGGER chunks_fts_insert;
DROP TRIGGER chunks_fts_update;
DROP TRIGGER chunks_fts_delete;
DROP TABLE chunks_fts;
DROP TABLE chunks_trigram;

-- What a passage is embedded as is now always `context_prefix || content`.
-- Web articles left the blank line between the two out of the prefix. Take the
-- prefix from the stored text, so the embedded text, and with it the hash each
-- stored vector is checked against, stays the same to the byte. The vectors
-- still match, so the trigger that has the vector index rebuilt sits this out.
DROP TRIGGER trg_vector_index_state_chunk_update;

UPDATE text_chunks
SET context_prefix = substr(contextualized_content, 1, length(contextualized_content) - length(content))
WHERE contextualized_content <> ''
  AND contextualized_content <> COALESCE(context_prefix, '') || content
  AND length(contextualized_content) >= length(content)
  AND substr(contextualized_content, length(contextualized_content) - length(content) + 1) = content;

ALTER TABLE text_chunks DROP COLUMN contextualized_content;

-- The shorter rows are still one to a page. Renumbering them past the last one
-- writes them again, packed, and frees the old pages. Nothing refers to these
-- numbers, and the order stays.
UPDATE text_chunks SET rowid = rowid + (SELECT MAX(rowid) FROM text_chunks);

CREATE TRIGGER trg_vector_index_state_chunk_update
AFTER UPDATE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

-- `content=''` keeps no copy of the text in the index, and `contentless_delete`
-- lets a passage be forgotten by its number alone, so one the index never had
-- does no harm. A search gets from that number to the passage through
-- `chunk_fts_rowids`: the table's own rowid would do without the join, but a
-- vacuum may renumber it.
CREATE VIRTUAL TABLE chunks_fts USING fts5(
    content,
    header,
    content='',
    contentless_delete=1,
    tokenize='porter unicode61 remove_diacritics 2'
);

CREATE VIRTUAL TABLE chunks_trigram USING fts5(
    content,
    header,
    content='',
    contentless_delete=1,
    tokenize='trigram'
);

INSERT INTO chunks_fts(rowid, content, header)
SELECT ids.fts_rowid, chunk.content, chunk.context_prefix
FROM chunk_fts_rowids ids JOIN text_chunks chunk ON chunk.id = ids.chunk_id
ORDER BY ids.fts_rowid;

INSERT INTO chunks_trigram(rowid, content, header)
SELECT ids.fts_rowid, chunk.content, chunk.context_prefix
FROM chunk_fts_rowids ids JOIN text_chunks chunk ON chunk.id = ids.chunk_id
ORDER BY ids.fts_rowid;

CREATE TRIGGER chunks_fts_insert AFTER INSERT ON text_chunks BEGIN
  INSERT INTO chunk_fts_rowids(chunk_id) VALUES (new.id);
  INSERT INTO chunks_fts(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
  INSERT INTO chunks_trigram(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
END;

CREATE TRIGGER chunks_fts_update AFTER UPDATE OF id, content, context_prefix ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunks_trigram WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  UPDATE chunk_fts_rowids SET chunk_id = new.id WHERE chunk_id = old.id;
  INSERT INTO chunks_fts(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
  INSERT INTO chunks_trigram(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
END;

CREATE TRIGGER chunks_fts_delete AFTER DELETE ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunks_trigram WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunk_fts_rowids WHERE chunk_id = old.id;
END;

-- migration: 20261229100000_drop_unused_indexes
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
