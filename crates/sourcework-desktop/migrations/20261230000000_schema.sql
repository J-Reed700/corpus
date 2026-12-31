-- Everything a new library starts with.
--
-- A library from before this file ran the migrations in `earlier/` instead, and ends
-- up with the same tables, word for word; a test holds the two together. So never
-- edit this file: change the schema with a new migration beside it.

CREATE TABLE documents (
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
, owner_conversation_id TEXT, error_message TEXT, sync_seq INTEGER NOT NULL DEFAULT 0);
CREATE INDEX idx_documents_checksum ON documents(checksum);
CREATE INDEX idx_documents_indexed ON documents(indexed_at DESC);
CREATE INDEX idx_documents_status_updated ON documents(status, updated_at DESC);
CREATE INDEX idx_document_source_group ON documents(json_extract(source_context, '$.group.id'));
CREATE INDEX idx_documents_owner_conversation
    ON documents(owner_conversation_id) WHERE owner_conversation_id IS NOT NULL;
CREATE INDEX idx_documents_file_path ON documents(file_path COLLATE NOCASE);
CREATE INDEX idx_documents_sync_seq
    ON documents(sync_seq, id);

CREATE TABLE text_chunks (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    content TEXT NOT NULL,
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
    page_number INTEGER CHECK(page_number IS NULL OR page_number > 0), from_ocr BOOLEAN NOT NULL DEFAULT 0 CHECK (from_ocr IN (0, 1)),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);
CREATE INDEX idx_chunks_composite ON text_chunks(document_id, chunk_index);
CREATE INDEX idx_chunk_section_order ON text_chunks(document_id, section, chunk_index);

CREATE TABLE text_embeddings (
    id TEXT PRIMARY KEY,
    chunk_id TEXT NOT NULL,
    embedding BLOB NOT NULL,
    model_name TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (chunk_id) REFERENCES text_chunks(id) ON DELETE CASCADE
);
CREATE INDEX idx_embeddings_chunk ON text_embeddings(chunk_id);
CREATE INDEX idx_embeddings_chunk_model ON text_embeddings(chunk_id, model_name);

CREATE TABLE embedding_generation_vectors (
    model_identity TEXT NOT NULL,
    chunk_id TEXT NOT NULL REFERENCES text_chunks(id) ON DELETE CASCADE,
    content_hash TEXT NOT NULL,
    embedding BLOB NOT NULL,
    dimension INTEGER NOT NULL,
    PRIMARY KEY(model_identity, chunk_id)
);
CREATE INDEX idx_embedding_generation_vectors_chunk_id
    ON embedding_generation_vectors(chunk_id);

CREATE TABLE vector_index_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    write_counter INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE image_embeddings (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    embedding BLOB NOT NULL,
    model_name TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);
CREATE INDEX idx_image_embeddings_document ON image_embeddings(document_id);

CREATE TABLE image_metadata (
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
CREATE INDEX idx_image_metadata_document_id
    ON image_metadata(document_id);

CREATE TABLE tags (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color TEXT NOT NULL DEFAULT '#6366f1',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_tags_name_lower ON tags(LOWER(name));

CREATE TABLE document_tags (
    document_id TEXT NOT NULL,
    tag_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (document_id, tag_id),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (tag_id) REFERENCES tags(id) ON DELETE CASCADE
);
CREATE INDEX idx_document_tags_document_id ON document_tags(document_id);
CREATE INDEX idx_document_tags_tag_id ON document_tags(tag_id);

CREATE TABLE mentions (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    type TEXT NOT NULL CHECK(type IN ('person', 'concept', 'wikilink')),
    metadata TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_mentions_type ON mentions(type);
CREATE INDEX idx_mentions_type_name ON mentions(type, name);

CREATE TABLE document_mentions (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    mention_id TEXT NOT NULL,
    context TEXT,
    position INTEGER,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (mention_id) REFERENCES mentions(id) ON DELETE CASCADE
);
CREATE INDEX idx_document_mentions_document_id ON document_mentions(document_id);
CREATE INDEX idx_document_mentions_mention_id ON document_mentions(mention_id);
CREATE INDEX idx_document_mentions_composite ON document_mentions(document_id, mention_id);

CREATE TABLE favorites (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL UNIQUE,
    added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);
CREATE INDEX idx_favorites_added_at ON favorites(added_at DESC);

CREATE TABLE recent_documents (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL UNIQUE,
    last_accessed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    access_count INTEGER NOT NULL DEFAULT 1,
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
);
CREATE INDEX idx_recent_documents_last_accessed ON recent_documents(last_accessed_at DESC);
CREATE INDEX idx_recent_documents_access_count ON recent_documents(access_count DESC);

CREATE TABLE conversation_spaces (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    icon TEXT,
    accent_color TEXT,
    space_prompt TEXT,
    tool_preferences_json TEXT,
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
, sensitivity TEXT NOT NULL DEFAULT 'personal'
    CHECK (sensitivity IN ('public', 'personal', 'sensitive', 'restricted')));
CREATE INDEX idx_conversation_spaces_sort ON conversation_spaces(sort_order, updated_at DESC);
CREATE INDEX idx_conversation_spaces_archived ON conversation_spaces(is_archived, updated_at DESC);

CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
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
, explorer_root TEXT, tangent_parent_id TEXT
    REFERENCES conversations(id) ON DELETE CASCADE, tangent_selection TEXT, tangent_context_message_count INTEGER NOT NULL DEFAULT 0, model_choice TEXT, program_id TEXT
    REFERENCES learning_programs(id) ON DELETE SET NULL, lesson_id TEXT
    REFERENCES learning_lessons(id) ON DELETE SET NULL, review_id TEXT
    REFERENCES git_reviews(id) ON DELETE SET NULL, is_system_ledger INTEGER NOT NULL DEFAULT 0
    CHECK (is_system_ledger IN (0, 1)));
CREATE INDEX idx_conversations_updated_at ON conversations(updated_at DESC);
CREATE INDEX idx_conversations_space_updated ON conversations(space_id, updated_at DESC);
CREATE INDEX idx_conversations_saved ON conversations(space_id, is_saved, updated_at DESC);
CREATE INDEX idx_conversations_bookmarked ON conversations(space_id, is_bookmarked, updated_at DESC);
CREATE INDEX idx_conversations_pinned ON conversations(space_id, is_pinned, pinned_at DESC);
CREATE INDEX idx_conversations_archived ON conversations(space_id, is_archived, updated_at DESC);
CREATE INDEX idx_conversations_explorer_root
    ON conversations(explorer_root, updated_at DESC)
    WHERE explorer_root IS NOT NULL;
CREATE INDEX idx_conversations_tangent_parent
    ON conversations(tangent_parent_id, updated_at DESC);
CREATE INDEX idx_conversations_program
    ON conversations(program_id, updated_at DESC)
    WHERE program_id IS NOT NULL;
CREATE INDEX idx_conversations_review_id ON conversations(review_id);
CREATE INDEX idx_conversations_lesson_id
    ON conversations(lesson_id);

CREATE TABLE conversation_messages (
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
CREATE UNIQUE INDEX idx_conversation_messages_sequence
    ON conversation_messages(conversation_id, sequence) WHERE sequence > 0;
CREATE INDEX idx_conversation_messages_conversation_id ON conversation_messages(conversation_id, created_at);
CREATE INDEX idx_conversation_messages_role ON conversation_messages(role);
CREATE INDEX idx_conversation_messages_status ON conversation_messages(conversation_id, status);

CREATE TABLE conversation_documents (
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
CREATE INDEX idx_conversation_documents_conversation_id ON conversation_documents(conversation_id);
CREATE INDEX idx_conversation_documents_document_id ON conversation_documents(document_id);

CREATE TABLE conversation_summaries (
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
CREATE INDEX idx_conversation_summaries_created_at ON conversation_summaries(created_at DESC);
CREATE INDEX idx_conversation_summaries_up_to_message_id
    ON conversation_summaries(up_to_message_id);

CREATE TABLE conversation_memory_vectors (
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
CREATE INDEX idx_conversation_memory_vectors_conversation_id ON conversation_memory_vectors(conversation_id);
CREATE INDEX idx_conversation_memory_vectors_created_at ON conversation_memory_vectors(created_at DESC);

CREATE TABLE conversation_message_bookmarks (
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
CREATE INDEX idx_message_bookmarks_conversation ON conversation_message_bookmarks(conversation_id, created_at DESC);
CREATE INDEX idx_message_bookmarks_message ON conversation_message_bookmarks(message_id);

CREATE TABLE conversation_web_sources (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    url TEXT NOT NULL,
    normalized_url TEXT NOT NULL,
    title TEXT,
    excerpt TEXT,
    relevance_score REAL,
    added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, content TEXT, content_fetched_at TEXT, content_truncated INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    UNIQUE (conversation_id, normalized_url)
);
CREATE INDEX idx_conversation_web_sources_conversation_added
    ON conversation_web_sources(conversation_id, added_at DESC);
CREATE INDEX idx_conversation_web_sources_normalized_url
    ON conversation_web_sources(normalized_url);

CREATE TABLE conversation_memory_state (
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

CREATE TABLE conversation_memory_evidence (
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
CREATE INDEX idx_conversation_memory_evidence_message
    ON conversation_memory_evidence(message_id);

CREATE TABLE conversation_memory_events (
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
CREATE INDEX idx_conversation_memory_events_revision
    ON conversation_memory_events(conversation_id, memory_revision DESC);

CREATE VIRTUAL TABLE conversation_search_fts USING fts5(
    conversation_id UNINDEXED,
    message_id UNINDEXED,
    source UNINDEXED,
    content,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE document_space_memberships (
    document_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (document_id, space_id),
    FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE,
    FOREIGN KEY (space_id) REFERENCES conversation_spaces(id) ON DELETE CASCADE
);
CREATE INDEX idx_document_space_memberships_space_doc
    ON document_space_memberships (space_id, document_id);

CREATE TABLE collaborator_profiles (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    email TEXT,
    avatar_url TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_collaborator_profiles_display_name
    ON collaborator_profiles(display_name COLLATE NOCASE);

CREATE TABLE conversation_space_members (
    space_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (space_id, member_id),
    FOREIGN KEY (space_id) REFERENCES conversation_spaces(id) ON DELETE CASCADE,
    FOREIGN KEY (member_id) REFERENCES collaborator_profiles(id) ON DELETE CASCADE
);
CREATE INDEX idx_conversation_space_members_space_role
    ON conversation_space_members(space_id, role);
CREATE INDEX idx_conversation_space_members_member_space
    ON conversation_space_members(member_id, space_id);

CREATE TABLE journals (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    icon TEXT,
    accent_color TEXT,
    space_prompt TEXT,
    tool_preferences_json TEXT,
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_journals_sort
    ON journals(sort_order, updated_at DESC);
CREATE INDEX idx_journals_archived
    ON journals(is_archived, updated_at DESC);

CREATE TABLE journal_conversation_entries (
    journal_space_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, pinned_at TEXT,
    PRIMARY KEY (journal_space_id, conversation_id),
    FOREIGN KEY (journal_space_id) REFERENCES journals(id) ON DELETE CASCADE,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);
CREATE INDEX idx_journal_conversation_entries_space_created
    ON journal_conversation_entries (journal_space_id, created_at DESC);
CREATE INDEX idx_journal_conversation_entries_conversation
    ON journal_conversation_entries (conversation_id, journal_space_id);

CREATE TABLE daily_notes_workspace (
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
, sources_json TEXT NOT NULL DEFAULT '[]', revision INTEGER NOT NULL DEFAULT 0);
CREATE INDEX idx_daily_notes_workspace_journal
    ON daily_notes_workspace(journal_id, updated_at DESC);
CREATE INDEX idx_daily_notes_workspace_updated_at
    ON daily_notes_workspace(updated_at DESC);

CREATE TABLE models (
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
CREATE INDEX idx_models_active_chat ON models(is_active_for_chat) WHERE is_active_for_chat = 1;
CREATE INDEX idx_models_active_embedding ON models(is_active_for_embedding) WHERE is_active_for_embedding = 1;
CREATE INDEX idx_models_active_utility
    ON models(is_active_for_utility) WHERE is_active_for_utility = 1;
CREATE INDEX idx_models_backend ON models(backend);

CREATE TABLE model_files (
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
CREATE INDEX idx_model_files_model_id ON model_files(model_id);
CREATE INDEX idx_model_files_status ON model_files(status);
CREATE UNIQUE INDEX idx_model_files_unique ON model_files(model_id, file_name);
CREATE INDEX idx_model_files_model_status
    ON model_files(model_id, status);

CREATE TABLE download_sessions (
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
CREATE INDEX idx_download_sessions_state ON download_sessions(state);
CREATE INDEX idx_download_sessions_created_at ON download_sessions(created_at);
CREATE INDEX idx_download_sessions_url ON download_sessions(url);
CREATE INDEX idx_download_sessions_model_id ON download_sessions(model_id);
CREATE INDEX idx_download_sessions_reconciliation
    ON download_sessions(model_id, model_file_name, created_at, id);
CREATE INDEX idx_download_sessions_terminal_reconciliation
    ON download_sessions(model_id, state, model_file_name)
    WHERE state IN ('completed', 'failed', 'cancelled')
      AND model_id IS NOT NULL
      AND model_file_name IS NOT NULL;

CREATE TABLE cluster_runs (
    id TEXT PRIMARY KEY,
    ran_at TEXT NOT NULL,
    doc_count INTEGER NOT NULL,
    cluster_count INTEGER NOT NULL,
    noise_count INTEGER NOT NULL,
    params_hash TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    llm_calls INTEGER NOT NULL
);
CREATE INDEX idx_cluster_runs_ran_at ON cluster_runs(ran_at DESC);

CREATE TABLE clusters (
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
CREATE INDEX idx_clusters_run_id ON clusters(run_id);
CREATE INDEX idx_clusters_fingerprint ON clusters(fingerprint);

CREATE TABLE cluster_members (
    cluster_id TEXT NOT NULL REFERENCES clusters(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL,
    membership_probability REAL NOT NULL,
    is_representative INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cluster_id, document_id)
);
CREATE INDEX idx_cluster_members_doc ON cluster_members(document_id);

CREATE TABLE chat_starter_cache (
    fingerprint TEXT PRIMARY KEY,
    starters_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_chat_starter_cache_created_at
    ON chat_starter_cache(created_at DESC);

CREATE TABLE passage_references (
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
CREATE INDEX idx_passage_references_created_at
    ON passage_references(created_at DESC);
CREATE INDEX idx_passage_references_document_id
    ON passage_references(document_id);
CREATE INDEX idx_passage_references_chunk_id
    ON passage_references(chunk_id);

CREATE TABLE study_decks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    focus TEXT NOT NULL,
    study_goal TEXT NOT NULL DEFAULT '',
    model_name TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE document_summaries (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    section TEXT,
    level TEXT NOT NULL CHECK(level IN ('document', 'section')),
    summary_text TEXT NOT NULL,
    model_identity TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_document_summaries_document
    ON document_summaries(document_id, level);
CREATE INDEX idx_document_summaries_identity
    ON document_summaries(model_identity);
CREATE UNIQUE INDEX idx_document_summaries_unique
    ON document_summaries(document_id, model_identity, level, COALESCE(section, ''));

CREATE TABLE schema_version (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL DEFAULT (unixepoch()),
    description TEXT
);

CREATE TABLE "conversation_memory_items" (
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
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, sync_seq INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    -- A replacement that is deleted leaves the pointer null rather than taking
    -- the item it replaced with it. Written against the canonical name: once
    -- the swap below completes, this resolves to this very table.
    FOREIGN KEY (superseded_by) REFERENCES conversation_memory_items(id) ON DELETE SET NULL
);
CREATE INDEX idx_conversation_memory_items_active
    ON conversation_memory_items(conversation_id, state, kind);
CREATE INDEX idx_memory_items_sync_seq
    ON conversation_memory_items(sync_seq, id);
CREATE INDEX idx_memory_items_catalog
    ON conversation_memory_items(created_at DESC, id DESC);
CREATE INDEX idx_memory_items_superseded_by
    ON conversation_memory_items(superseded_by) WHERE superseded_by IS NOT NULL;
CREATE INDEX idx_conversation_memory_items_superseded_by
    ON conversation_memory_items(superseded_by);

CREATE TABLE conversation_memory_suppressions (
    message_id TEXT NOT NULL REFERENCES conversation_messages(id) ON DELETE CASCADE,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    content_digest TEXT NOT NULL,
    PRIMARY KEY(message_id,start_byte,end_byte,content_digest)
);

CREATE TABLE vault_write_outbox (
    note_id TEXT PRIMARY KEY NOT NULL,
    revision TEXT NOT NULL,
    mirror_complete INTEGER NOT NULL DEFAULT 0,
    retry_at INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE summary_work_queue (
    document_id TEXT PRIMARY KEY NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    requested_at INTEGER NOT NULL,
    retry_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX summary_work_queue_order ON summary_work_queue(requested_at, document_id);

CREATE TABLE vault_rescan_seen (
    run_id TEXT NOT NULL,
    note_id TEXT NOT NULL,
    PRIMARY KEY (run_id, note_id)
);
CREATE INDEX idx_vault_rescan_seen_run
    ON vault_rescan_seen(run_id);

CREATE TABLE summary_vector_cleanup (
    vector_id TEXT NOT NULL,
    model_identity TEXT NOT NULL,
    requested_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (model_identity, vector_id)
);
CREATE INDEX summary_vector_cleanup_order
    ON summary_vector_cleanup(model_identity, requested_at, vector_id);

CREATE TABLE custom_collections (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('manual', 'snapshot')),
    parent_id TEXT REFERENCES custom_collections(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_custom_collections_sibling_name
    ON custom_collections(COALESCE(parent_id, ''), name COLLATE NOCASE);
CREATE INDEX idx_custom_collections_parent_id
    ON custom_collections(parent_id);

CREATE TABLE custom_collection_documents (
    collection_id TEXT NOT NULL REFERENCES custom_collections(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    PRIMARY KEY (collection_id, document_id)
);
CREATE INDEX idx_custom_collection_documents_document_id
    ON custom_collection_documents(document_id);

CREATE TABLE learning_programs (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, goal TEXT NOT NULL, status TEXT NOT NULL CHECK(status IN ('draft','active')),
  revision INTEGER NOT NULL, prior_knowledge TEXT NOT NULL, minutes_per_session INTEGER NOT NULL,
  model_name TEXT NOT NULL, current_lesson_id TEXT, created_at INTEGER NOT NULL
, content_revision INTEGER NOT NULL DEFAULT 0, verifier_audit TEXT NOT NULL DEFAULT 'off'
    CHECK(verifier_audit IN ('off','on')), verifier_web_search INTEGER NOT NULL DEFAULT 0
    CHECK(verifier_web_search IN (0,1)), verifier_consent_at INTEGER, verifier_consent_provider TEXT, course_depth TEXT CHECK (course_depth IS NULL OR course_depth IN ('focused', 'course', 'deep_dive')));

CREATE TABLE learning_modules (
  id TEXT PRIMARY KEY, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL, title TEXT NOT NULL, summary TEXT NOT NULL, outcomes_json TEXT NOT NULL, prerequisite_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(prerequisite_ids_json)), project_json TEXT NOT NULL DEFAULT 'null' CHECK (json_valid(project_json)),
  UNIQUE(program_id, ordinal), UNIQUE(program_id, id)
);

CREATE TABLE learning_lessons (
  id TEXT PRIMARY KEY, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  module_id TEXT NOT NULL REFERENCES learning_modules(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL,
  title TEXT NOT NULL, objective TEXT NOT NULL, estimated_minutes INTEGER NOT NULL,
  preparation TEXT NOT NULL CHECK(preparation IN ('outline','ready')), completed INTEGER NOT NULL DEFAULT 0, curriculum_state TEXT NOT NULL DEFAULT 'outline'
    CHECK(curriculum_state IN ('outline','ready','completed','skipped','replaced','challenged')), replacement_lesson_id TEXT,
  UNIQUE(module_id, ordinal), UNIQUE(program_id, id)
);

CREATE TABLE learning_sources (
  id TEXT NOT NULL, program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
  title TEXT NOT NULL, url TEXT, excerpt TEXT NOT NULL, acquired_at INTEGER NOT NULL,
  PRIMARY KEY(program_id, id)
);

CREATE TABLE learning_blocks (
  lesson_id TEXT NOT NULL REFERENCES learning_lessons(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL,
  kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL, source_ids_json TEXT NOT NULL, rubric_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(rubric_json)),
  PRIMARY KEY(lesson_id, ordinal)
);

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
    updated_at INTEGER NOT NULL, deleted_at INTEGER, deletion_reason TEXT, added_by TEXT NOT NULL DEFAULT 'research'
    CHECK(added_by IN ('user','research','outline','import','verifier')), selection_note TEXT NULL, found_by_search INTEGER NOT NULL DEFAULT 0 CHECK(found_by_search IN (0,1)),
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
    acquired_at INTEGER NOT NULL, snapshot_hash TEXT, not_a_source TEXT NULL, admission_policy TEXT NULL,
    PRIMARY KEY(program_id,id),
    UNIQUE(program_id,source_id,version_number),
    UNIQUE(program_id,source_id,content_sha256),
    FOREIGN KEY(program_id,source_id)
        REFERENCES learning_source_library(program_id,id) ON DELETE CASCADE
);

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
    submitted_at INTEGER, task_kind TEXT NOT NULL DEFAULT 'independent' CHECK (task_kind IN ('independent','guided')), revises_session_id TEXT REFERENCES learning_practice_sessions(id) ON DELETE SET NULL,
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
    expected_minutes INTEGER NOT NULL CHECK(expected_minutes >= 1),
    allowed_aids_json TEXT NOT NULL,
    passing_score REAL NOT NULL CHECK(passing_score >= 0 AND passing_score <= 1),
    rubric_json TEXT NOT NULL,
    feedback_timing TEXT NOT NULL CHECK(feedback_timing IN ('immediate','after_batch','after_submission')),
    source_version_ids_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('draft','accepted','retired')),
    change_reason TEXT NOT NULL,
    created_at INTEGER NOT NULL, scope_kind TEXT CHECK(scope_kind IN ('lesson','module','course')), scope_id TEXT,
    PRIMARY KEY(id,revision),
    UNIQUE(program_id,id,revision),
    CHECK(
        (predecessor_revision IS NULL AND revision=1)
        OR predecessor_revision=revision-1
    )
);
CREATE INDEX learning_assessment_blueprints_program
    ON learning_assessment_blueprints(program_id,status,created_at DESC,id,revision);
CREATE INDEX learning_assessment_blueprints_scope
    ON learning_assessment_blueprints(program_id, scope_kind, scope_id, status, revision DESC);

CREATE TABLE learning_assessment_blueprint_slots (
    blueprint_id TEXT NOT NULL,
    blueprint_revision INTEGER NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK(format IN (
        'single_choice','multi_select','true_false','short_answer','cloze','matching','ordering','explanation','artifact'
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
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK(format IN (
        'single_choice','multi_select','true_false','short_answer','cloze','matching','ordering','explanation','artifact'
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
    created_at INTEGER NOT NULL, review_status TEXT NOT NULL DEFAULT 'agreed'
    CHECK(review_status IN ('agreed','disputed','dropped','reported')), origin TEXT NOT NULL DEFAULT 'bank'
    CHECK(origin IN ('lesson','bank','migrated')), lesson_id TEXT, source_quote TEXT NOT NULL DEFAULT '', left_items_json TEXT NOT NULL DEFAULT '[]',
    UNIQUE(program_id,content_sha256),
    UNIQUE(program_id,id)
);
CREATE INDEX learning_assessment_candidates_lesson
    ON learning_assessment_candidates(program_id, lesson_id, review_status);

CREATE TABLE learning_assessment_candidate_outcomes (
    candidate_id TEXT NOT NULL REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE CASCADE,
    PRIMARY KEY(candidate_id,outcome_id)
);

CREATE TABLE learning_assessment_answer_keys (
    candidate_id TEXT PRIMARY KEY REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    explanation TEXT NOT NULL
, key_json TEXT NOT NULL DEFAULT '{}', distractor_rationales_json TEXT NOT NULL DEFAULT '[]');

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
    expected_minutes INTEGER NOT NULL CHECK(expected_minutes >= 1),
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
    submitted_at INTEGER, mode TEXT NOT NULL DEFAULT 'graded' CHECK(mode IN ('graded','practice')), scope_kind TEXT CHECK(scope_kind IN ('lesson','module','course')), scope_id TEXT,
    FOREIGN KEY(blueprint_id,blueprint_revision)
        REFERENCES learning_assessment_blueprints(id,revision) ON DELETE CASCADE,
    CHECK(
        (status='submitted' AND submitted_at IS NOT NULL)
        OR (status!='submitted' AND submitted_at IS NULL)
    )
);
CREATE INDEX learning_assessment_forms_program
    ON learning_assessment_forms(program_id,created_at DESC,id);
CREATE INDEX learning_assessment_forms_scope
    ON learning_assessment_forms(program_id, scope_kind, scope_id, created_at DESC);

CREATE TABLE learning_assessment_form_items (
    form_id TEXT NOT NULL REFERENCES learning_assessment_forms(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    candidate_id TEXT NOT NULL REFERENCES learning_assessment_candidates(id) ON DELETE CASCADE,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK(format IN (
        'single_choice','multi_select','true_false','short_answer','cloze','matching','ordering','explanation','artifact'
    )),
    difficulty INTEGER NOT NULL CHECK(difficulty BETWEEN 1 AND 5),
    prompt TEXT NOT NULL,
    options_json TEXT NOT NULL,
    artifact_kind TEXT,
    rubric_json TEXT NOT NULL,
    points REAL NOT NULL CHECK(points > 0),
    previously_exposed INTEGER NOT NULL CHECK(previously_exposed IN (0,1)), option_order_json TEXT NOT NULL DEFAULT '[]', left_items_json TEXT NOT NULL DEFAULT '[]', key_json TEXT, explanation TEXT, distractor_rationales_json TEXT,
    PRIMARY KEY(form_id,ordinal),
    UNIQUE(form_id,candidate_id)
);

CREATE TABLE learning_assessment_form_item_outcomes (
    form_id TEXT NOT NULL,
    item_ordinal INTEGER NOT NULL,
    outcome_id TEXT NOT NULL REFERENCES learning_outcome_definitions(id) ON DELETE CASCADE,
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
    text_response TEXT,
    ordered_values_json TEXT NOT NULL,
    artifact_json TEXT,
    assistance_json TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL, selected_indices_json TEXT NOT NULL DEFAULT '[]', blank_responses_json TEXT NOT NULL DEFAULT '[]', matches_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY(form_id,item_ordinal,revision),
    FOREIGN KEY(form_id,item_ordinal)
        REFERENCES learning_assessment_form_items(form_id,ordinal) ON DELETE CASCADE
);

CREATE TABLE learning_assessment_submissions (
    form_id TEXT PRIMARY KEY REFERENCES learning_assessment_forms(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    payload_hash TEXT NOT NULL,
    score REAL NOT NULL CHECK(score >= 0 AND score <= 1),
    passed INTEGER CHECK(passed IN (0,1)),
    grade_status TEXT NOT NULL CHECK(grade_status IN (
        'deterministic','provisional','uncertain','needs_review','pending'
    )),
    grader_model TEXT,
    grader_disagreement_json TEXT NOT NULL,
    feedback TEXT NOT NULL,
    submitted_at INTEGER NOT NULL
, score_without_overrides REAL
    CHECK(score_without_overrides IS NULL OR (score_without_overrides >= 0 AND score_without_overrides <= 1)), pending_items INTEGER NOT NULL DEFAULT 0 CHECK(pending_items >= 0));

CREATE TABLE learning_assessment_item_results (
    form_id TEXT NOT NULL REFERENCES learning_assessment_submissions(form_id) ON DELETE CASCADE,
    item_ordinal INTEGER NOT NULL,
    score REAL NOT NULL CHECK(score >= 0 AND score <= 1),
    correct INTEGER CHECK(correct IN (0,1)),
    grade_status TEXT NOT NULL CHECK(grade_status IN (
        'deterministic','provisional','uncertain','needs_review','pending'
    )),
    feedback TEXT NOT NULL,
    points_earned REAL NOT NULL DEFAULT 0
    CHECK(points_earned >= 0), points_possible REAL NOT NULL DEFAULT 1
    CHECK(points_possible > 0), detail TEXT NOT NULL DEFAULT '', learner_override INTEGER NOT NULL DEFAULT 0 CHECK(learner_override IN (0,1)), rationale_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY(form_id,item_ordinal),
    FOREIGN KEY(form_id,item_ordinal)
        REFERENCES learning_assessment_form_items(form_id,ordinal) ON DELETE CASCADE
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

CREATE TABLE learning_curriculum_revisions (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    predecessor_id TEXT REFERENCES learning_curriculum_revisions(id) ON DELETE SET NULL,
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
    submitted_at INTEGER, evaluation_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(evaluation_json)), revision INTEGER NOT NULL DEFAULT 0,
    CHECK(
        (status='active' AND submitted_at IS NULL)
        OR (status!='active' AND submitted_at IS NOT NULL)
    )
);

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

CREATE TABLE learning_practical_activities (
    id TEXT PRIMARY KEY,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    lesson_id TEXT NOT NULL,
    predecessor_id TEXT,
    kind TEXT NOT NULL CHECK(kind IN (
        'code_lab','debugging','code_review','incident','system_design',
        'project','interview','conversation','writing_revision','custom','exercise'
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
    updated_at INTEGER NOT NULL, builtin_runtime TEXT
    CHECK(builtin_runtime IS NULL OR (builtin_runtime IN ('javascript','python') AND runtime_kind='none')), builtin_runtime_version TEXT
    CHECK((builtin_runtime IS NULL AND builtin_runtime_version IS NULL)
       OR (builtin_runtime IS NOT NULL AND builtin_runtime_version IS NOT NULL AND length(builtin_runtime_version) BETWEEN 1 AND 128)),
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
    completed_at INTEGER, builtin_runtime TEXT
    CHECK(builtin_runtime IS NULL OR (builtin_runtime IN ('javascript','python') AND engine IS NULL AND image_id IS NULL)), builtin_runtime_version TEXT
    CHECK((builtin_runtime IS NULL AND builtin_runtime_version IS NULL)
       OR (builtin_runtime IS NOT NULL AND builtin_runtime_version IS NOT NULL AND length(builtin_runtime_version) BETWEEN 1 AND 128)), exercise_session_id TEXT REFERENCES learning_exercise_sessions(id) ON DELETE SET NULL, scope TEXT CHECK(scope IS NULL OR scope IN ('shown','all','input')),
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
CREATE INDEX learning_practical_runs_exercise_session ON learning_practical_runs(exercise_session_id, created_at) WHERE exercise_session_id IS NOT NULL;

CREATE TABLE learning_practical_run_checks (
    run_id TEXT NOT NULL REFERENCES learning_practical_runs(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
    name TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('passed','failed','error','not_run')),
    message TEXT NOT NULL,
    duration_ms INTEGER, detail_json TEXT,
    PRIMARY KEY(run_id,ordinal)
);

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

CREATE TABLE "study_cards" (
    id TEXT PRIMARY KEY,
    deck_id TEXT NOT NULL REFERENCES study_decks(id) ON DELETE CASCADE,
    question TEXT NOT NULL,
    answer TEXT NOT NULL,
    options_json TEXT NOT NULL,
    correct_index INTEGER NOT NULL CHECK(correct_index >= 0),
    explanation TEXT NOT NULL,
    source_json TEXT NOT NULL,
    topic TEXT NOT NULL,
    due_at INTEGER NOT NULL,
    interval_days INTEGER NOT NULL DEFAULT 0,
    review_count INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    format TEXT NOT NULL DEFAULT 'multiple_choice'
        CHECK(format IN ('multiple_choice','question_answer')),
    stability REAL, difficulty REAL, last_reviewed_at INTEGER, suspended INTEGER NOT NULL DEFAULT 0 CHECK(suspended IN (0, 1))) STRICT;
CREATE INDEX study_cards_deck_due ON study_cards(deck_id, due_at);

CREATE TABLE study_reviews (
    id TEXT PRIMARY KEY,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    reviewed_at INTEGER NOT NULL,
    rating TEXT NOT NULL CHECK(rating IN ('again','hard','good','easy')),
    mode TEXT NOT NULL CHECK(mode IN ('flashcard','quiz')),
    correct INTEGER,
    selected_option INTEGER) STRICT;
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

CREATE TABLE learning_recall_card_profiles (
    card_id TEXT PRIMARY KEY REFERENCES study_cards(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    format TEXT NOT NULL CHECK(format IN (
        'multiple_choice','question_answer','cloze','reverse','code_prediction','reconstruction'
    )),
    prompt_json TEXT NOT NULL,
    answer_json TEXT NOT NULL,
    source_version_ids_json TEXT NOT NULL DEFAULT '[]',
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

CREATE TABLE explorer_folders (
    root TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    added_at TEXT NOT NULL,
    last_opened_at TEXT NOT NULL
, instructions TEXT, space_id TEXT
    REFERENCES conversation_spaces(id) ON DELETE SET NULL, last_thread_id TEXT
    REFERENCES conversations(id) ON DELETE SET NULL);
CREATE INDEX idx_explorer_folders_order
    ON explorer_folders(pinned DESC, last_opened_at DESC);
CREATE INDEX idx_explorer_folders_last_thread_id
    ON explorer_folders(last_thread_id);
CREATE INDEX idx_explorer_folders_space_id
    ON explorer_folders(space_id);

CREATE TABLE learning_lesson_verifications (
    lesson_id TEXT PRIMARY KEY REFERENCES learning_lessons(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    policy TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    report_json TEXT NOT NULL CHECK(json_valid(report_json)),
    checked_at INTEGER NOT NULL
);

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
    heartbeat_at INTEGER, cause_code TEXT, saved_work INTEGER NOT NULL DEFAULT 0, recovery_mark INTEGER NOT NULL DEFAULT 0, unsaved_starts INTEGER NOT NULL DEFAULT 0, rank INTEGER, revision INTEGER NOT NULL DEFAULT 0 CHECK(revision >= 0),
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

CREATE TABLE job_checkpoints (
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    data_json TEXT NOT NULL CHECK(json_valid(data_json)),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(job_id,key)
);

CREATE TABLE learning_jobs (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    base_revision_number INTEGER NOT NULL DEFAULT 0 CHECK(base_revision_number >= 0),
    content_revision INTEGER
);
CREATE INDEX learning_jobs_program ON learning_jobs(program_id);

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
CREATE INDEX learning_source_checks_history
    ON learning_source_refresh_checks(program_id,source_id,checked_at DESC);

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

CREATE TABLE document_chunk_stats (
    document_id TEXT PRIMARY KEY NOT NULL,
    chunks INTEGER NOT NULL DEFAULT 0,
    content_chars INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE summary_work_progress (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    call_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    summary_text TEXT NOT NULL,
    PRIMARY KEY (document_id, call_id)
);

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
CREATE INDEX idx_learning_lesson_reviews_job_id
    ON learning_lesson_reviews(job_id);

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

CREATE TABLE "chat_images" (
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
CREATE INDEX idx_chat_images_message ON chat_images(message_id);
CREATE INDEX idx_chat_images_conversation ON chat_images(conversation_id);
CREATE INDEX idx_chat_images_request ON chat_images(request_id);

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

CREATE TABLE "source_trust_outcomes" (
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
CREATE INDEX source_trust_outcomes_cell ON source_trust_outcomes(level, claim_kind, at);
CREATE INDEX source_trust_outcomes_origin ON source_trust_outcomes(origin_key, at);
CREATE INDEX source_trust_outcomes_claim ON source_trust_outcomes(claim_id, label_source);

CREATE TABLE sourcing_owner_cache (
    cache_key TEXT PRIMARY KEY NOT NULL,
    subject_name TEXT NOT NULL,
    subject_kind TEXT NOT NULL,
    origins_json TEXT NOT NULL,
    resolved_by TEXT,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_sourcing_owner_cache_updated_at
    ON sourcing_owner_cache(updated_at);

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

CREATE TABLE learning_quiz_settings (
    program_id TEXT PRIMARY KEY REFERENCES learning_programs(id) ON DELETE CASCADE,
    quiz_pass REAL NOT NULL DEFAULT 0.7 CHECK(quiz_pass > 0 AND quiz_pass <= 1),
    test_pass REAL NOT NULL DEFAULT 0.75 CHECK(test_pass > 0 AND test_pass <= 1),
    exam_pass REAL NOT NULL DEFAULT 0.75 CHECK(exam_pass > 0 AND exam_pass <= 1),
    written_answers INTEGER NOT NULL DEFAULT 1 CHECK(written_answers IN (0,1)),
    updated_at INTEGER NOT NULL
);

CREATE TABLE chunk_fts_rowids (
    fts_rowid INTEGER PRIMARY KEY,
    chunk_id TEXT NOT NULL UNIQUE
);

CREATE TABLE conversation_search_fts_rowids (
    fts_rowid INTEGER PRIMARY KEY,
    source TEXT NOT NULL CHECK(source IN ('title','message','bookmark')),
    source_id TEXT NOT NULL,
    UNIQUE(source, source_id)
);

CREATE TABLE study_deck_targets (
    deck_id TEXT PRIMARY KEY REFERENCES study_decks(id) ON DELETE CASCADE,
    target_at INTEGER NOT NULL
) STRICT;

CREATE TABLE "conversation_memory_attributes" (
    item_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    scope_kind TEXT CHECK(scope_kind IN ('conversation','space','folder','course','personal')),
    scope_key TEXT,
    valid_from TEXT,
    valid_until TEXT,
    verified_at TEXT,
    forgotten INTEGER NOT NULL DEFAULT 0 CHECK(forgotten IN (0,1)), forgotten_scope_kind TEXT
    CHECK (forgotten_scope_kind IN
        ('inherited', 'conversation', 'space', 'folder', 'course', 'personal')), forgotten_scope_key TEXT, forgotten_space_level TEXT,
    CHECK ((COALESCE(scope_kind,'') IN ('space','folder','course')) = (scope_key IS NOT NULL)),
    CHECK (valid_from IS NULL OR valid_until IS NULL OR valid_from < valid_until)
);
CREATE INDEX idx_memory_attributes_scope
    ON conversation_memory_attributes(scope_kind, scope_key, forgotten);

CREATE TABLE library_owner (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    owner_id TEXT NOT NULL
) STRICT;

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

CREATE TABLE learning_drills (
    id TEXT PRIMARY KEY,
    language TEXT,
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
    taken_at INTEGER, material TEXT NOT NULL DEFAULT 'code'
    CHECK(material IN ('code','passage'))
    CHECK((material = 'code') = (language IS NOT NULL)), source_json TEXT
    CHECK(source_json IS NULL OR json_valid(source_json))
    CHECK((material = 'passage') = (source_json IS NOT NULL)), lesson_id TEXT REFERENCES learning_lessons(id) ON DELETE SET NULL,
    CHECK((status = 'ready' AND taken_at IS NULL) OR (status = 'taken' AND taken_at IS NOT NULL)),
    CHECK((suite IS NULL) = (runner IS NULL))
) STRICT;
CREATE INDEX learning_drills_shelf ON learning_drills(program_id, material, language, status, created_at);
CREATE INDEX learning_drills_lesson ON learning_drills(lesson_id) WHERE lesson_id IS NOT NULL;

CREATE TABLE learning_drill_patterns (
    drill_id TEXT NOT NULL REFERENCES learning_drills(id) ON DELETE CASCADE,
    pattern_id TEXT NOT NULL,
    PRIMARY KEY(drill_id, pattern_id)
) STRICT;
CREATE INDEX learning_drill_patterns_pattern ON learning_drill_patterns(pattern_id, drill_id);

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
CREATE INDEX learning_drill_attempts_drill ON learning_drill_attempts(drill_id);

CREATE TABLE "learning_lesson_teaching_findings" (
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
  resolved_at INTEGER, part_changed_at INTEGER, identity TEXT NOT NULL DEFAULT 'place' CHECK(identity IN ('place','finding')),
  CHECK((state = 'resolved') = (resolution IS NOT NULL)),
  CHECK((state = 'resolved') = (resolved_at IS NOT NULL)),
  PRIMARY KEY(lesson_id, finding_key)
);

CREATE TABLE learning_drill_pattern_schedules (
    material TEXT NOT NULL CHECK(material = 'passage' OR material GLOB 'code:?*' OR material GLOB 'problem:?*'),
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

CREATE TABLE learning_course_plan_lessons (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outline_revision INTEGER NOT NULL CHECK(outline_revision >= 0),
    lesson_id TEXT NOT NULL,
    entry_json TEXT NOT NULL CHECK(json_valid(entry_json)),
    entry_revision INTEGER NOT NULL DEFAULT 1 CHECK(entry_revision >= 1),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, outline_revision, lesson_id)
) STRICT;

CREATE TABLE learning_course_plan_entry_history (
    program_id TEXT NOT NULL REFERENCES learning_programs(id) ON DELETE CASCADE,
    outline_revision INTEGER NOT NULL CHECK(outline_revision >= 0),
    lesson_id TEXT NOT NULL,
    entry_revision INTEGER NOT NULL CHECK(entry_revision >= 1),
    entry_json TEXT NOT NULL CHECK(json_valid(entry_json)),
    replaced_at INTEGER NOT NULL,
    PRIMARY KEY(program_id, outline_revision, lesson_id, entry_revision)
) STRICT;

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

CREATE TABLE tutor_card_askings (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL REFERENCES study_cards(id) ON DELETE CASCADE,
    review_count INTEGER NOT NULL,
    asked_at INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, card_id, review_count)
);
CREATE INDEX idx_tutor_card_askings_card_id
    ON tutor_card_askings(card_id);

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

CREATE TABLE vault_note_documents (
    note_id TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL UNIQUE REFERENCES documents(id) ON DELETE CASCADE
);

CREATE TABLE vault_mirror_state (
    note_id TEXT PRIMARY KEY NOT NULL,
    last_mirrored_sha256 TEXT NOT NULL
, writing_sha256 TEXT, mirrored_text_sha256 TEXT);

CREATE TABLE vault_conflicts (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    note_id TEXT NOT NULL,
    note_title TEXT NOT NULL,
    copy_id TEXT,
    copy_title TEXT,
    set_aside_path TEXT,
    created_at TEXT NOT NULL
);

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
CREATE INDEX idx_content_edits_reverts_edit_id
    ON content_edits(reverts_edit_id);

CREATE TABLE content_edit_receipts (
    edit_id TEXT NOT NULL REFERENCES content_edits(id) ON DELETE CASCADE,
    reactor TEXT NOT NULL,
    receipt_json TEXT NOT NULL,
    PRIMARY KEY(edit_id, reactor)
) STRICT;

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

CREATE TABLE git_reviews (
    id TEXT PRIMARY KEY NOT NULL,
    root TEXT,                          -- canonical worktree root; NULL for a change
                                        -- request reviewed without a clone (§11.8)
    title TEXT NOT NULL,
    comparison_json TEXT NOT NULL,      -- ComparisonSpec as asked
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
, lens_json TEXT);
CREATE INDEX idx_git_reviews_root ON git_reviews(root, updated_at DESC);

CREATE TABLE git_review_snapshots (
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

CREATE TABLE git_review_files (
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

CREATE TABLE git_review_discussions (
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
, origin TEXT NOT NULL DEFAULT 'local'
    CHECK (origin IN ('local', 'forge')), forge_thread_id TEXT, forge_url TEXT);
CREATE INDEX idx_git_review_discussions_file
    ON git_review_discussions(review_id, path, start_line);
CREATE INDEX idx_git_review_discussions_snapshot
    ON git_review_discussions(snapshot_id);
CREATE UNIQUE INDEX idx_git_review_discussions_forge
    ON git_review_discussions(review_id, forge_thread_id) WHERE forge_thread_id IS NOT NULL;

CREATE TABLE git_review_comments (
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
, forge_comment_id TEXT, forge_author_json TEXT, forge_url TEXT, publish_state TEXT NOT NULL DEFAULT 'local'
    CHECK (publish_state IN ('local', 'pending', 'published', 'failed')), publish_error TEXT);
CREATE INDEX idx_git_review_comments_discussion
    ON git_review_comments(discussion_id, created_at);
CREATE INDEX idx_git_review_comments_conversation
    ON git_review_comments(conversation_id) WHERE conversation_id IS NOT NULL;
CREATE UNIQUE INDEX idx_git_review_comments_forge
    ON git_review_comments(discussion_id, forge_comment_id) WHERE forge_comment_id IS NOT NULL;

CREATE TABLE git_review_marks (
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    viewed_blob TEXT NOT NULL,
    viewed_at INTEGER NOT NULL,
    PRIMARY KEY (review_id, path)
);

CREATE TABLE git_review_kept_blobs (
    review_id TEXT NOT NULL REFERENCES git_reviews(id) ON DELETE CASCADE,
    blob TEXT NOT NULL,
    text TEXT NOT NULL,
    size INTEGER NOT NULL CHECK (size >= 0),
    kept_at INTEGER NOT NULL,
    PRIMARY KEY (review_id, blob)
);

CREATE TABLE git_review_presets (
    id TEXT PRIMARY KEY NOT NULL,
    root TEXT,                          -- NULL: every repository
    name TEXT NOT NULL,
    filter_json TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE git_review_repositories (
    root TEXT PRIMARY KEY NOT NULL,
    default_base TEXT,                  -- overrides the detected default branch
    generated_globs_json TEXT NOT NULL DEFAULT '[]',
    last_preset_id TEXT REFERENCES git_review_presets(id) ON DELETE SET NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_git_review_repositories_preset
    ON git_review_repositories(last_preset_id) WHERE last_preset_id IS NOT NULL;

CREATE TABLE git_review_forge_hosts (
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

CREATE TABLE git_review_change_requests (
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
CREATE INDEX idx_code_tangents_file ON code_tangents(root, path, start_line);
CREATE INDEX idx_code_tangents_review ON code_tangents(review_id) WHERE review_id IS NOT NULL;

CREATE TABLE review_lenses (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('auto', 'general', 'code', 'editorial', 'research', 'contract', 'custom')),
    rubric TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL DEFAULT 0 CHECK (position >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE hub_clients (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    token_digest BLOB NOT NULL UNIQUE CHECK (length(token_digest) = 32),
    created_at TEXT NOT NULL,
    revoked_at TEXT
) STRICT;

CREATE TABLE hub_grants (
    client_id TEXT PRIMARY KEY REFERENCES hub_clients(id) ON DELETE CASCADE,
    read_vaults_json TEXT NOT NULL CHECK (json_valid(read_vaults_json)),
    read_ceiling TEXT CHECK (read_ceiling IS NULL OR read_ceiling IN ('public', 'personal', 'sensitive')),
    include_personal_memory INTEGER NOT NULL DEFAULT 0 CHECK (include_personal_memory IN (0, 1)),
    write_vaults_json TEXT NOT NULL CHECK (json_valid(write_vaults_json)),
    capabilities TEXT NOT NULL,
    auto_accept_pool_memory INTEGER NOT NULL DEFAULT 0 CHECK (auto_accept_pool_memory IN (0, 1))
) STRICT;

CREATE TABLE document_provenance (
    document_id TEXT PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    instance_id TEXT NOT NULL,
    client_id TEXT,
    trust TEXT NOT NULL CHECK (trust IN ('owner', 'client', 'untrusted')),
    observed_at TEXT NOT NULL
) STRICT;

CREATE TABLE hub_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    client_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    outcome TEXT NOT NULL,
    result_ids_json TEXT NOT NULL CHECK (json_valid(result_ids_json)),
    latency_ms INTEGER NOT NULL CHECK (latency_ms >= 0)
) STRICT;
CREATE INDEX idx_hub_audit_at ON hub_audit(at);
CREATE INDEX idx_hub_audit_client_at ON hub_audit(client_id, at);

CREATE TABLE hub_scope_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    generation INTEGER NOT NULL DEFAULT 0
, default_sensitivity TEXT, sync_seq INTEGER NOT NULL DEFAULT 0) STRICT;

CREATE TABLE hub_staged_blobs (
    client_id TEXT NOT NULL REFERENCES hub_clients(id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    uploaded_at TEXT NOT NULL,
    PRIMARY KEY (client_id, sha256)
) STRICT;
CREATE INDEX idx_hub_staged_blobs_uploaded_at
    ON hub_staged_blobs(uploaded_at);

CREATE TABLE hub_uplink_spaces (
    space_id TEXT PRIMARY KEY REFERENCES conversation_spaces(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    updated_at TEXT NOT NULL
, remote_vault_id TEXT) STRICT;

CREATE TABLE hub_spoke_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    role TEXT NOT NULL DEFAULT 'hub' CHECK (role IN ('hub', 'spoke')),
    hub_url TEXT,
    credential_ref TEXT,
    updated_at TEXT NOT NULL
, memory_forwarding TEXT NOT NULL DEFAULT 'off'
    CHECK (memory_forwarding IN ('off', 'propose_to_hub')), allow_insecure_http INTEGER NOT NULL DEFAULT 0) STRICT;

CREATE TABLE hub_proposals (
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
CREATE INDEX idx_hub_proposals_state_created
    ON hub_proposals(state, created_at DESC, id);

CREATE TABLE hub_pull_sync_state (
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
, last_scope_fingerprint TEXT) STRICT;

CREATE TABLE hub_pulled_memories (
    hub_instance_id TEXT NOT NULL,
    remote_memory_id TEXT NOT NULL,
    local_memory_id TEXT NOT NULL REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    last_synced_at TEXT NOT NULL, last_remote_updated_at TEXT, tombstoned_by_hub INTEGER NOT NULL DEFAULT 0, origin TEXT NOT NULL DEFAULT 'hub'
    CHECK (origin IN ('hub', 'spoke_forwarded')), remote_scope_kind TEXT NOT NULL DEFAULT 'space'
    CHECK (remote_scope_kind IN ('personal', 'space')), remote_vault_id TEXT, withdrawn_by_hub INTEGER NOT NULL DEFAULT 0
    CHECK (withdrawn_by_hub IN (0, 1)), forget_requested_here INTEGER NOT NULL DEFAULT 0
    CHECK (forget_requested_here IN (0, 1)),
    PRIMARY KEY (hub_instance_id, remote_memory_id)
) STRICT;
CREATE INDEX idx_hub_pulled_memories_local
    ON hub_pulled_memories(local_memory_id);

CREATE TABLE hub_memory_origins (
    item_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    client_id TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_hub_memory_origins_client_op
    ON hub_memory_origins(client_id, operation_id);

CREATE TABLE hub_forwarded_memories (
    local_memory_id TEXT PRIMARY KEY REFERENCES conversation_memory_items(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL UNIQUE,
    remote_memory_id TEXT,
    forwarded_at TEXT NOT NULL
, proposal_id TEXT);

CREATE TABLE hub_memory_tombstones (
    item_id TEXT NOT NULL,
    scope_kind TEXT NOT NULL CHECK (scope_kind IN ('personal', 'space')),
    scope_key TEXT NOT NULL DEFAULT '',
    source_space_id TEXT,
    origin_client_id TEXT,
    origin_operation_id TEXT,
    tombstoned_at TEXT NOT NULL, sync_seq INTEGER NOT NULL DEFAULT 0, source_sensitivity TEXT,
    PRIMARY KEY (item_id, scope_kind, scope_key),
    CHECK (
        (scope_kind = 'personal' AND scope_key = '')
        OR (scope_kind = 'space' AND scope_key <> '')
    )
);
CREATE INDEX idx_hub_memory_tombstones_ts
    ON hub_memory_tombstones(tombstoned_at, item_id);
CREATE INDEX idx_hub_memory_tombstones_sync_seq
    ON hub_memory_tombstones(sync_seq, item_id);

CREATE TABLE watched_files (
    path TEXT PRIMARY KEY,
    size_bytes INTEGER NOT NULL,
    modified_ms INTEGER NOT NULL,
    -- NULL when the file held nothing that could be indexed. Deliberately not a
    -- foreign key: a document the user removes from the library must stay on
    -- record here, or the next pass would import its file again.
    document_id TEXT
) WITHOUT ROWID;
CREATE INDEX idx_watched_files_document_id ON watched_files(document_id);

CREATE TABLE hub_host_settings (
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

-- The rows a new library starts with.
INSERT INTO vector_index_state (id, write_counter)
VALUES (1, 0);
INSERT INTO conversation_spaces (id, name, description, icon, accent_color, space_prompt, tool_preferences_json, is_archived, sort_order, sensitivity, created_at, updated_at)
VALUES ('space_general', 'General', 'Default space for all conversations', NULL, NULL, NULL, NULL, 0, 0, 'personal', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
INSERT INTO collaborator_profiles (id, display_name, email, avatar_url)
VALUES ('member_local_owner', 'Local Owner', NULL, NULL);
INSERT INTO conversation_space_members (space_id, member_id, role)
VALUES ('space_general', 'member_local_owner', 'owner');
INSERT INTO models (id, model_name, model_id, description, base_path, total_size_bytes, model_type, architecture, status, last_used_at, use_count, is_active_for_chat, is_active_for_embedding, metadata, backend, is_active_for_utility, storage_kind, storage_path, embedding_artifact_identity, downloaded_at)
VALUES ('__ollama_server__', 'Ollama Server', '__ollama_server__', NULL, '', 0, 'chat', 'ollama', 'completed', NULL, 0, 0, 0, '{"synthetic":true,"source":"ollama_server_row"}', 'ollama', 0, 'remote_ollama', NULL, NULL, CURRENT_TIMESTAMP);
INSERT INTO schema_version (version, applied_at, description)
VALUES (16, unixepoch(), 'Unified schema with conversations, model downloads, and memory vectors');
INSERT INTO hub_scope_state (id, generation, default_sensitivity, sync_seq)
VALUES (1, 0, NULL, 1);
INSERT INTO hub_spoke_settings (id, role, hub_url, credential_ref, updated_at, memory_forwarding, allow_insecure_http)
VALUES (1, 'hub', NULL, NULL, '1970-01-01T00:00:00Z', 'off', 0);
INSERT INTO hub_pull_sync_state (id, hub_url, hub_instance_id, state, doc_cursor, docs_complete, memory_cursor, memories_complete, disconnect_on_complete, docs_synced, docs_deduped, memories_synced, memories_deduped, last_error, started_at, updated_at, completed_at, last_scope_fingerprint)
VALUES (1, NULL, NULL, 'idle', NULL, 0, NULL, 0, 0, 0, 0, 0, 0, NULL, NULL, '1970-01-01T00:00:00Z', NULL, NULL);
INSERT INTO hub_host_settings (id, enabled, auto_start, bind_addr, allow_hosts_json, allow_origins_json, default_vault_sensitivity, updated_at)
VALUES (1, 0, 0, '127.0.0.1:7420', '[]', '[]', 'personal', '1970-01-01T00:00:00Z');

CREATE TRIGGER trg_vector_index_state_chunk_insert
AFTER INSERT ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_chunk_delete
AFTER DELETE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_embedding_insert
AFTER INSERT ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_embedding_update
AFTER UPDATE ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_embedding_delete
AFTER DELETE ON text_embeddings BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_generation_insert
AFTER INSERT ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_generation_update
AFTER UPDATE ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_generation_delete
AFTER DELETE ON embedding_generation_vectors BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_conversations_require_valid_space_insert
BEFORE INSERT ON conversations
WHEN NOT EXISTS (
    SELECT 1
    FROM conversation_spaces s
    WHERE s.id = NEW.space_id
)
BEGIN
    SELECT RAISE(ABORT, 'conversation must belong to an existing space');
END;

CREATE TRIGGER trg_conversations_require_valid_space_update
BEFORE UPDATE OF space_id ON conversations
WHEN NOT EXISTS (
    SELECT 1
    FROM conversation_spaces s
    WHERE s.id = NEW.space_id
)
BEGIN
    SELECT RAISE(ABORT, 'conversation must belong to an existing space');
END;

CREATE TRIGGER trg_conversation_transcript_revision_ai
AFTER INSERT ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = NEW.conversation_id;
END;

CREATE TRIGGER trg_conversation_transcript_revision_au
AFTER UPDATE OF content, role, status ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = NEW.conversation_id;
END;

CREATE TRIGGER trg_conversation_transcript_revision_ad
AFTER DELETE ON conversation_messages
BEGIN
    UPDATE conversations
    SET transcript_revision = transcript_revision + 1
    WHERE id = OLD.conversation_id;
END;

CREATE TRIGGER trg_conversation_memory_vectors_invalidate_au
AFTER UPDATE OF content ON conversation_messages
BEGIN
    DELETE FROM conversation_memory_vectors WHERE message_id = NEW.id;
END;

CREATE TRIGGER ensure_single_active_chat_model
    BEFORE UPDATE OF is_active_for_chat ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_chat = 1
BEGIN
    UPDATE models SET is_active_for_chat = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER ensure_single_active_embedding_model
    BEFORE UPDATE OF is_active_for_embedding ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_embedding = 1
BEGIN
    UPDATE models SET is_active_for_embedding = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER ensure_single_active_utility_model
    BEFORE UPDATE OF is_active_for_utility ON models
    FOR EACH ROW
    WHEN NEW.is_active_for_utility = 1
BEGIN
    UPDATE models SET is_active_for_utility = 0 WHERE id != NEW.id;
END;

CREATE TRIGGER cleanup_download_sessions_after_model_delete
AFTER DELETE ON models
FOR EACH ROW
WHEN OLD.model_id IS NOT NULL
BEGIN
    DELETE FROM download_sessions
    WHERE model_id = OLD.model_id;
END;

CREATE TRIGGER trg_conversation_memory_invalidate_au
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

CREATE TRIGGER document_summaries_capture_vector_delete
AFTER DELETE ON document_summaries
BEGIN
    INSERT OR IGNORE INTO summary_vector_cleanup(vector_id, model_identity)
    VALUES ('summary_' || OLD.id, OLD.model_identity);
END;

CREATE TRIGGER workspace_note_revision
AFTER UPDATE ON daily_notes_workspace
WHEN NEW.revision = OLD.revision
BEGIN
    UPDATE daily_notes_workspace SET revision = OLD.revision + 1 WHERE id = NEW.id;
END;

CREATE TRIGGER learning_program_jobs_deleted BEFORE DELETE ON learning_programs
BEGIN
    DELETE FROM jobs WHERE id IN (SELECT job_id FROM learning_jobs WHERE program_id = OLD.id);
END;

CREATE TRIGGER text_chunks_stats_insert
AFTER INSERT ON text_chunks
BEGIN
    INSERT INTO document_chunk_stats (document_id, chunks, content_chars)
    VALUES (NEW.document_id, 1, LENGTH(NEW.content))
    ON CONFLICT(document_id) DO UPDATE SET
        chunks = chunks + 1,
        content_chars = content_chars + LENGTH(NEW.content);
END;

CREATE TRIGGER text_chunks_stats_delete
AFTER DELETE ON text_chunks
BEGIN
    UPDATE document_chunk_stats
    SET chunks = chunks - 1,
        content_chars = content_chars - LENGTH(OLD.content)
    WHERE document_id = OLD.document_id;
    DELETE FROM document_chunk_stats
    WHERE document_id = OLD.document_id AND chunks <= 0;
END;

CREATE TRIGGER text_chunks_stats_update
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

CREATE TRIGGER documents_invariants_before_insert
BEFORE INSERT ON documents
WHEN NEW.id IS NULL
  OR NEW.size_bytes < 0
  OR typeof(NEW.size_bytes) <> 'integer'
  OR NEW.status NOT IN ('pending', 'processing', 'indexed', 'failed')
BEGIN
    SELECT RAISE(ABORT, 'documents invariant: id required, size_bytes nonnegative, and status valid');
END;

CREATE TRIGGER documents_invariants_before_update
BEFORE UPDATE OF id, size_bytes, status ON documents
WHEN NEW.id IS NULL
  OR NEW.size_bytes < 0
  OR typeof(NEW.size_bytes) <> 'integer'
  OR NEW.status NOT IN ('pending', 'processing', 'indexed', 'failed')
BEGIN
    SELECT RAISE(ABORT, 'documents invariant: id required, size_bytes nonnegative, and status valid');
END;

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

CREATE TRIGGER jobs_revision AFTER UPDATE ON jobs
WHEN NEW.revision = OLD.revision
BEGIN
    UPDATE jobs SET revision = OLD.revision + 1 WHERE id = NEW.id;
END;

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

CREATE TRIGGER content_edits_leave_with_their_card
AFTER DELETE ON study_cards
BEGIN
    DELETE FROM content_edits WHERE kind='study.card' AND content_key=OLD.id;
END;

CREATE TRIGGER trg_hub_scope_documents_ai
AFTER INSERT ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_documents_ad
AFTER DELETE ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_documents_au_owner
AFTER UPDATE OF owner_conversation_id ON documents
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_memberships_ai
AFTER INSERT ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_memberships_ad
AFTER DELETE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_memberships_au
AFTER UPDATE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_spaces_au_sensitivity
AFTER UPDATE OF sensitivity ON conversation_spaces
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_scope_spaces_ad
AFTER DELETE ON conversation_spaces
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_hub_sync_seq_documents_ai
AFTER INSERT ON documents
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER trg_hub_sync_seq_documents_au
AFTER UPDATE OF checksum, file_name, mime_type, canonical_url, size_bytes, owner_conversation_id, status ON documents
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER trg_hub_sync_seq_memberships_ai
AFTER INSERT ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.document_id;
END;

CREATE TRIGGER trg_hub_sync_seq_memberships_ad
AFTER DELETE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = OLD.document_id;
END;

CREATE TRIGGER trg_hub_sync_seq_memberships_au
AFTER UPDATE ON document_space_memberships
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE documents
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id IN (OLD.document_id, NEW.document_id);
END;

CREATE TRIGGER trg_hub_sync_seq_spaces_au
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

CREATE TRIGGER trg_hub_memory_tombstone_on_space_sensitivity_raise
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

CREATE TRIGGER trg_hub_sync_seq_memory_items_ai
AFTER INSERT ON conversation_memory_items
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER trg_hub_sync_seq_memory_items_au
AFTER UPDATE OF kind, label, state, updated_at ON conversation_memory_items
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.id;
END;

CREATE TRIGGER trg_hub_sync_seq_memory_attrs_ai
AFTER INSERT ON conversation_memory_attributes
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.item_id;
END;

CREATE TRIGGER trg_hub_sync_seq_memory_attrs_au
AFTER UPDATE OF scope_kind, scope_key, valid_from, valid_until, verified_at, forgotten ON conversation_memory_attributes
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE id = NEW.item_id;
END;

CREATE TRIGGER trg_hub_sync_seq_memory_state_ai
AFTER INSERT ON conversation_memory_state
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id = NEW.conversation_id;
END;

CREATE TRIGGER trg_hub_sync_seq_memory_state_au
AFTER UPDATE OF validity ON conversation_memory_state
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE conversation_memory_items
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE conversation_id = NEW.conversation_id;
END;

CREATE TRIGGER trg_hub_sync_seq_conversations_au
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

CREATE TRIGGER trg_hub_sync_seq_tombstones_ai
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

CREATE TRIGGER trg_hub_sync_seq_tombstones_au
AFTER UPDATE OF tombstoned_at, scope_kind, scope_key, source_space_id ON hub_memory_tombstones
BEGIN
    UPDATE hub_scope_state SET sync_seq = sync_seq + 1 WHERE id = 1;
    UPDATE hub_memory_tombstones
    SET sync_seq = (SELECT sync_seq FROM hub_scope_state WHERE id = 1)
    WHERE item_id = NEW.item_id
      AND scope_kind = NEW.scope_kind
      AND scope_key = NEW.scope_key;
END;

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

CREATE TRIGGER trg_hub_scope_host_settings_au_default_sensitivity
AFTER UPDATE OF default_vault_sensitivity ON hub_host_settings
WHEN OLD.default_vault_sensitivity IS NOT NEW.default_vault_sensitivity
BEGIN
    UPDATE hub_scope_state SET generation = generation + 1 WHERE id = 1;
END;

CREATE TRIGGER trg_vector_index_state_chunk_update
AFTER UPDATE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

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

-- The statistics a library from before this file started with, which SQLite plans
-- queries by. `ANALYZE` on the whole schema would add numbers for empty tables, and
-- some queries would then use a worse index. The app refreshes them when it closes.
ANALYZE sqlite_schema;
INSERT INTO sqlite_stat1(tbl, idx, stat) VALUES
    ('collaborator_profiles', 'idx_collaborator_profiles_display_name', '1 1'),
    ('collaborator_profiles', 'sqlite_autoindex_collaborator_profiles_1', '1 1'),
    ('conversation_messages', 'idx_conversation_messages_sequence', '0 0 0'),
    ('conversation_search_fts_config', 'conversation_search_fts_config', '1 1'),
    ('conversation_search_fts_data', NULL, '2'),
    ('conversation_space_members', 'idx_conversation_space_members_member_space', '1 1 1'),
    ('conversation_space_members', 'idx_conversation_space_members_space_role', '1 1 1'),
    ('conversation_space_members', 'sqlite_autoindex_conversation_space_members_1', '1 1 1'),
    ('conversation_spaces', 'idx_conversation_spaces_archived', '1 1 1'),
    ('conversation_spaces', 'idx_conversation_spaces_sort', '1 1 1'),
    ('conversation_spaces', 'sqlite_autoindex_conversation_spaces_1', '1 1'),
    ('conversation_spaces', 'sqlite_autoindex_conversation_spaces_2', '1 1'),
    ('models', 'idx_models_active_chat', '0 0'),
    ('models', 'idx_models_active_embedding', '0 0'),
    ('models', 'idx_models_active_utility', '0 0'),
    ('models', 'idx_models_backend', '1 1'),
    ('models', 'sqlite_autoindex_models_1', '1 1'),
    ('models', 'sqlite_autoindex_models_2', '1 1'),
    ('schema_version', NULL, '1'),
    ('vector_index_state', NULL, '1');
ANALYZE sqlite_schema;
