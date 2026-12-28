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
