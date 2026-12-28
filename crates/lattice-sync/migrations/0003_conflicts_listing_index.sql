-- Align pending-conflict listing index with `ORDER BY created_at ASC, id ASC`
-- so PostgreSQL serves `PENDING_CONFLICTS_SQL` in index order without sorting.
DROP INDEX IF EXISTS idx_conflicts_user_status;
CREATE INDEX idx_conflicts_user_status
    ON conflicts (user_id, status, created_at ASC, id ASC);
