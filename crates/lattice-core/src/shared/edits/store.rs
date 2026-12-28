//! SQLite persistence for `content_edits` and `content_edit_receipts`.

use std::collections::HashMap;

use serde_json::Value;
use sqlx::{sqlite::SqliteRow, QueryBuilder, Row, Sqlite, SqliteConnection};

use super::types::{
    ContentAddress, ContentEditOutcome, ContentEditQuery, ContentRef, EditOp, EditOrigin,
};
use crate::shared::error::Result;
use crate::shared::persistence::{Database, WriteTx};

#[derive(Debug, Clone)]
pub(super) struct StoredEditRow {
    pub id: String,
    pub kind: String,
    pub content_key: String,
    pub seq: i64,
    pub origin: EditOrigin,
    pub target: Option<ContentAddress>,
    pub ops: Vec<EditOp>,
    pub inverse: Vec<EditOp>,
    pub before_revision: String,
    pub after_revision: String,
    pub reverts_edit_id: Option<String>,
    pub request_sha256: String,
    pub outcome: Option<ContentEditOutcome>,
    pub created_at: i64,
}

pub(super) struct NewEditRow<'a> {
    pub id: &'a str,
    pub content: &'a ContentRef,
    pub scope_feature: &'a str,
    pub scope_container: &'a str,
    pub seq: i64,
    pub origin: &'a EditOrigin,
    pub target: Option<&'a ContentAddress>,
    pub ops: &'a [EditOp],
    pub inverse: &'a [EditOp],
    pub before_revision: &'a str,
    pub after_revision: &'a str,
    pub reverts_edit_id: Option<&'a str>,
    pub request_sha256: &'a str,
    pub app_version: &'a str,
    pub created_at: i64,
}

const SELECT_BY_ID: &str = "SELECT id, kind, content_key, seq, origin_json, \
     target_json, ops_json, inverse_json, before_revision, after_revision, \
     reverts_edit_id, request_sha256, outcome_json, created_at \
     FROM content_edits WHERE id = ?";
const SELECT_ENTITY_EDITS: &str = "SELECT id, kind, content_key, seq, origin_json, \
     target_json, ops_json, inverse_json, before_revision, after_revision, \
     reverts_edit_id, request_sha256, outcome_json, created_at \
     FROM content_edits WHERE kind = ? AND content_key = ? ORDER BY seq ASC";
const SELECT_QUERY_PREFIX: &str = "SELECT id, kind, content_key, seq, origin_json, \
     target_json, ops_json, inverse_json, before_revision, after_revision, \
     reverts_edit_id, request_sha256, outcome_json, created_at \
     FROM content_edits WHERE 1 = 1";

fn parse_row(row: &SqliteRow) -> Result<StoredEditRow> {
    let origin: EditOrigin = serde_json::from_str(&row.get::<String, _>("origin_json"))?;
    let target: Option<ContentAddress> = row
        .get::<Option<String>, _>("target_json")
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let ops: Vec<EditOp> = serde_json::from_str(&row.get::<String, _>("ops_json"))?;
    let inverse: Vec<EditOp> = serde_json::from_str(&row.get::<String, _>("inverse_json"))?;
    let outcome: Option<ContentEditOutcome> = row
        .get::<Option<String>, _>("outcome_json")
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    Ok(StoredEditRow {
        id: row.get("id"),
        kind: row.get("kind"),
        content_key: row.get("content_key"),
        seq: row.get("seq"),
        origin,
        target,
        ops,
        inverse,
        before_revision: row.get("before_revision"),
        after_revision: row.get("after_revision"),
        reverts_edit_id: row.get("reverts_edit_id"),
        request_sha256: row.get("request_sha256"),
        outcome,
        created_at: row.get("created_at"),
    })
}

pub(super) async fn find_edit_by_id(
    connection: &mut SqliteConnection,
    id: &str,
) -> Result<Option<StoredEditRow>> {
    let row = sqlx::query(SELECT_BY_ID)
        .bind(id)
        .fetch_optional(connection)
        .await?;
    row.as_ref().map(parse_row).transpose()
}

pub(super) async fn load_entity_edits(
    connection: &mut SqliteConnection,
    content: &ContentRef,
) -> Result<Vec<StoredEditRow>> {
    let rows = sqlx::query(SELECT_ENTITY_EDITS)
        .bind(&content.kind)
        .bind(&content.key)
        .fetch_all(connection)
        .await?;
    rows.iter().map(parse_row).collect()
}

pub(super) async fn insert_edit(tx: &mut WriteTx, row: &NewEditRow<'_>) -> Result<()> {
    let origin_json = serde_json::to_string(row.origin)?;
    let target_json = row.target.map(serde_json::to_string).transpose()?;
    let ops_json = serde_json::to_string(row.ops)?;
    let inverse_json = serde_json::to_string(row.inverse)?;
    sqlx::query(
        "INSERT INTO content_edits (id, kind, content_key, scope_feature, scope_container, seq, \
         origin_json, target_json, ops_json, inverse_json, before_revision, after_revision, \
         reverts_edit_id, request_sha256, outcome_json, app_version, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
    )
    .bind(row.id)
    .bind(&row.content.kind)
    .bind(&row.content.key)
    .bind(row.scope_feature)
    .bind(row.scope_container)
    .bind(row.seq)
    .bind(origin_json)
    .bind(target_json)
    .bind(ops_json)
    .bind(inverse_json)
    .bind(row.before_revision)
    .bind(row.after_revision)
    .bind(row.reverts_edit_id)
    .bind(row.request_sha256)
    .bind(row.app_version)
    .bind(row.created_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn set_outcome(
    tx: &mut WriteTx,
    edit_id: &str,
    outcome: &ContentEditOutcome,
) -> Result<()> {
    let outcome_json = serde_json::to_string(outcome)?;
    sqlx::query("UPDATE content_edits SET outcome_json = ? WHERE id = ?")
        .bind(outcome_json)
        .bind(edit_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn insert_receipt(
    tx: &mut WriteTx,
    edit_id: &str,
    reactor: &str,
    receipt: &Value,
) -> Result<()> {
    let receipt_json = serde_json::to_string(receipt)?;
    sqlx::query(
        "INSERT INTO content_edit_receipts (edit_id, reactor, receipt_json) VALUES (?, ?, ?)",
    )
    .bind(edit_id)
    .bind(reactor)
    .bind(receipt_json)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn receipts_for_edit(
    connection: &mut SqliteConnection,
    edit_id: &str,
) -> Result<HashMap<String, Value>> {
    let rows =
        sqlx::query("SELECT reactor, receipt_json FROM content_edit_receipts WHERE edit_id = ?")
            .bind(edit_id)
            .fetch_all(connection)
            .await?;
    let mut receipts = HashMap::with_capacity(rows.len());
    for row in rows {
        let reactor: String = row.get("reactor");
        let receipt: Value = serde_json::from_str(&row.get::<String, _>("receipt_json"))?;
        receipts.insert(reactor, receipt);
    }
    Ok(receipts)
}

pub(super) async fn receipt_for_edit_and_reactor(
    connection: &mut SqliteConnection,
    edit_id: &str,
    reactor: &str,
) -> Result<Option<Value>> {
    let json_text: Option<String> = sqlx::query_scalar(
        "SELECT receipt_json FROM content_edit_receipts WHERE edit_id = ? AND reactor = ?",
    )
    .bind(edit_id)
    .bind(reactor)
    .fetch_optional(connection)
    .await?;
    json_text
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(Into::into)
}

pub(super) async fn query_edits(
    connection: &mut SqliteConnection,
    query: &ContentEditQuery,
) -> Result<Vec<StoredEditRow>> {
    let mut builder = QueryBuilder::<Sqlite>::new(SELECT_QUERY_PREFIX);

    if let Some(scope) = &query.scope {
        builder.push(" AND scope_feature = ");
        builder.push_bind(&scope.feature);
        builder.push(" AND scope_container = ");
        builder.push_bind(&scope.container);
    }

    if !query.contents.is_empty() {
        let pairs: Vec<(&str, &str)> = query
            .contents
            .iter()
            .map(|content| (content.kind.as_str(), content.key.as_str()))
            .collect();
        let pairs_json = serde_json::to_string(&pairs)?;
        builder
            .push(" AND (kind, content_key) IN (SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]') FROM json_each(")
            .push_bind(pairs_json)
            .push("))");
    }

    if let Some(since) = query.since {
        builder.push(" AND created_at >= ");
        builder.push_bind(since);
    }

    builder.push(" ORDER BY created_at DESC, seq DESC, rowid DESC");
    let rows = builder.build().fetch_all(connection).await?;
    rows.iter().map(parse_row).collect()
}

struct PruneCandidate {
    id: String,
    kind: String,
    content_key: String,
    reverts_edit_id: Option<String>,
    settled: bool,
    created_at: i64,
}

/// Computes which rows in one entity's `seq ASC` edit history may be pruned
/// without disturbing the latest edit, any unsettled/recent edit, or any
/// revert pair connected to a kept edit.
fn select_entity_prunable_ids(group: &[PruneCandidate], cutoff_ms: i64) -> Vec<String> {
    if group.len() < 2 {
        return Vec::new();
    }
    let mut keep = vec![false; group.len()];
    if let Some(last) = keep.last_mut() {
        *last = true;
    }
    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(group.len());
    for (idx, row) in group.iter().enumerate() {
        id_to_idx.insert(row.id.as_str(), idx);
        if !row.settled || row.created_at >= cutoff_ms {
            if let Some(flag) = keep.get_mut(idx) {
                *flag = true;
            }
        }
    }

    // Keep connected revert pairs intact so `standing_edits` never misreads
    // an orphaned half of a revert pair.
    let mut changed = true;
    while changed {
        changed = false;
        for (idx, row) in group.iter().enumerate() {
            let Some(target_idx) = row
                .reverts_edit_id
                .as_deref()
                .and_then(|id| id_to_idx.get(id))
                .copied()
            else {
                continue;
            };
            let row_kept = keep.get(idx).copied().unwrap_or(true);
            let target_kept = keep.get(target_idx).copied().unwrap_or(true);
            if row_kept && !target_kept {
                if let Some(flag) = keep.get_mut(target_idx) {
                    *flag = true;
                    changed = true;
                }
            } else if target_kept && !row_kept {
                if let Some(flag) = keep.get_mut(idx) {
                    *flag = true;
                    changed = true;
                }
            }
        }
    }

    group
        .iter()
        .enumerate()
        .filter_map(|(idx, row)| {
            if !keep.get(idx).copied().unwrap_or(true) {
                Some(row.id.clone())
            } else {
                None
            }
        })
        .collect()
}

/// Deletes one bounded batch of settled `content_edits` older than `cutoff_ms`
/// (and their cascaded `content_edit_receipts`), while always preserving each
/// entity's latest edit, unsettled/recent edits, and any revert pair linked to
/// a preserved edit.
pub(crate) async fn prune_settled_batch(
    db: &Database,
    cutoff_ms: i64,
    batch_size: i64,
) -> Result<u64> {
    if batch_size <= 0 {
        return Ok(0);
    }
    // Streaming page size per read transaction so large histories are scanned
    // incrementally in bounded memory without capping total entities visited.
    let page_entity_limit = batch_size.clamp(1, 64);
    let page_entity_limit_usize = usize::try_from(page_entity_limit).unwrap_or(64);
    let max_rows = usize::try_from(batch_size).unwrap_or(usize::MAX);
    let mut to_delete: Vec<String> = Vec::new();
    let mut cursor: Option<(String, String)> = None;

    loop {
        let mut builder = QueryBuilder::<Sqlite>::new(
            "SELECT id, kind, content_key, reverts_edit_id, \
                    CASE WHEN outcome_json IS NOT NULL THEN 1 ELSE 0 END AS settled, \
                    created_at \
             FROM content_edits \
             WHERE (kind, content_key) IN (\
                 SELECT DISTINCT e.kind, e.content_key \
                 FROM content_edits e \
                 WHERE e.outcome_json IS NOT NULL \
                   AND e.created_at < ",
        );
        builder.push_bind(cutoff_ms);
        builder.push(
            " AND EXISTS (\
                   SELECT 1 FROM content_edits newer \
                   WHERE newer.kind = e.kind \
                     AND newer.content_key = e.content_key \
                     AND newer.seq > e.seq\
               ) \
               AND NOT EXISTS (\
                   SELECT 1 FROM content_edits rev \
                   WHERE rev.reverts_edit_id = e.id \
                     AND (\
                         rev.outcome_json IS NULL \
                         OR rev.created_at >= ",
        );
        builder.push_bind(cutoff_ms);
        builder.push(
            " OR NOT EXISTS (\
                             SELECT 1 FROM content_edits n2 \
                             WHERE n2.kind = rev.kind \
                               AND n2.content_key = rev.content_key \
                               AND n2.seq > rev.seq\
                         )\
                     )\
               )",
        );
        if let Some((cursor_kind, cursor_key)) = &cursor {
            builder.push(" AND (e.kind > ");
            builder.push_bind(cursor_kind.as_str());
            builder.push(" OR (e.kind = ");
            builder.push_bind(cursor_kind.as_str());
            builder.push(" AND e.content_key > ");
            builder.push_bind(cursor_key.as_str());
            builder.push("))");
        }
        builder.push(" ORDER BY e.kind ASC, e.content_key ASC LIMIT ");
        builder.push_bind(page_entity_limit);
        builder.push(") ORDER BY kind ASC, content_key ASC, seq ASC");

        let mut read = db.begin_read().await?;
        let rows = builder.build().fetch_all(&mut *read).await?;
        read.commit().await?;

        if rows.is_empty() {
            break;
        }

        let candidates: Vec<PruneCandidate> = rows
            .into_iter()
            .map(|row| PruneCandidate {
                id: row.get("id"),
                kind: row.get("kind"),
                content_key: row.get("content_key"),
                reverts_edit_id: row.get("reverts_edit_id"),
                settled: row.get::<i64, _>("settled") != 0,
                created_at: row.get("created_at"),
            })
            .collect();

        let last_entity = candidates
            .last()
            .map(|row| (row.kind.clone(), row.content_key.clone()));

        let mut entities_in_page = 0usize;
        let mut batch_full = false;
        let mut start = 0usize;
        while start < candidates.len() {
            let Some(first) = candidates.get(start) else {
                break;
            };
            let mut end = start + 1;
            while let Some(next) = candidates.get(end) {
                if next.kind == first.kind && next.content_key == first.content_key {
                    end += 1;
                } else {
                    break;
                }
            }
            entities_in_page += 1;
            if let Some(group) = candidates.get(start..end) {
                let entity_ids = select_entity_prunable_ids(group, cutoff_ms);
                if !entity_ids.is_empty() {
                    if !to_delete.is_empty()
                        && to_delete.len().saturating_add(entity_ids.len()) > max_rows
                    {
                        batch_full = true;
                        break;
                    }
                    to_delete.extend(entity_ids);
                    if to_delete.len() >= max_rows {
                        batch_full = true;
                        break;
                    }
                }
            }
            start = end;
        }

        if batch_full || entities_in_page < page_entity_limit_usize {
            break;
        }
        let Some(next_cursor) = last_entity else {
            break;
        };
        cursor = Some(next_cursor);
    }

    if to_delete.is_empty() {
        return Ok(0);
    }

    let ids_json = serde_json::to_string(&to_delete)?;
    let mut tx = db.begin_write().await?;
    let deleted =
        sqlx::query("DELETE FROM content_edits WHERE id IN (SELECT value FROM json_each(?))")
            .bind(ids_json)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

#[cfg(test)]
mod prune_tests {
    use super::*;

    async fn insert_raw_edit(
        db: &Database,
        id: &str,
        key: &str,
        seq: i64,
        reverts_edit_id: Option<&str>,
        settled: bool,
        created_at: i64,
    ) {
        let mut tx = db.begin_write().await.unwrap();
        let outcome = if settled { Some("{}") } else { None };
        sqlx::query(
            "INSERT INTO content_edits (id, kind, content_key, scope_feature, scope_container, seq, \
             origin_json, target_json, ops_json, inverse_json, before_revision, after_revision, \
             reverts_edit_id, request_sha256, outcome_json, app_version, created_at) \
             VALUES (?, 'lesson', ?, 'learning', 'course-1', ?, '\"user\"', NULL, '[]', '[]', \
             'rev-a', 'rev-b', ?, 'sha', ?, '1.0.0', ?)",
        )
        .bind(id)
        .bind(key)
        .bind(seq)
        .bind(reverts_edit_id)
        .bind(outcome)
        .bind(created_at)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO content_edit_receipts (edit_id, reactor, receipt_json) VALUES (?, 'claims', '{}')",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn prune_settled_batch_preserves_latest_unsettled_recent_and_active_revert_chains() {
        let pool = crate::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        let db = Database::new(pool.clone());

        let cutoff = 1_000_000;
        // Entity A: old settled e1, old revert e2 of e1, fresh e3 -> e1 + e2 both prunable, e3 kept.
        insert_raw_edit(&db, "a1", "doc-a", 1, None, true, 100).await;
        insert_raw_edit(&db, "a2", "doc-a", 2, Some("a1"), true, 200).await;
        insert_raw_edit(&db, "a3", "doc-a", 3, None, true, cutoff + 50).await;

        // Entity B: old settled b1 reverted by fresh b2 -> both kept.
        insert_raw_edit(&db, "b1", "doc-b", 1, None, true, 100).await;
        insert_raw_edit(&db, "b2", "doc-b", 2, Some("b1"), true, cutoff + 10).await;

        // Entity C: single old edit c1 -> latest edit must be kept.
        insert_raw_edit(&db, "c1", "doc-c", 1, None, true, 100).await;

        // Entity D: old unsettled d1 + old settled d2 -> d1 unsettled, d2 latest -> both kept.
        insert_raw_edit(&db, "d1", "doc-d", 1, None, false, 100).await;
        insert_raw_edit(&db, "d2", "doc-d", 2, None, true, 200).await;

        let deleted = prune_settled_batch(&db, cutoff, 100).await.unwrap();
        assert_eq!(deleted, 2);

        let remaining: Vec<String> =
            sqlx::query_scalar("SELECT id FROM content_edits ORDER BY id ASC")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(remaining, vec!["a3", "b1", "b2", "c1", "d1", "d2"]);

        // Cascaded receipts for a1 and a2 are also removed.
        let receipts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM content_edit_receipts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(receipts, 6);

        // Second pass finds nothing else to prune.
        assert_eq!(prune_settled_batch(&db, cutoff, 100).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn prune_settled_batch_advances_cursor_past_more_than_64_two_hop_preserved_revert_chains()
    {
        let pool = crate::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        let db = Database::new(pool.clone());

        let cutoff = 1_000_000;
        // 70 entities (>64 SQL page size) each with a 2-hop revert chain anchored
        // by a recent/latest edit: e1 <- e2 (old, settled) <- e3 (recent, latest).
        // All 3 edits per entity must be preserved, so none produce prunable IDs.
        for i in 0..70u32 {
            let key = format!("chain-{i:03}");
            let e1 = format!("c-{i:03}-1");
            let e2 = format!("c-{i:03}-2");
            let e3 = format!("c-{i:03}-3");
            insert_raw_edit(&db, &e1, &key, 1, None, true, 100).await;
            insert_raw_edit(&db, &e2, &key, 2, Some(&e1), true, 200).await;
            insert_raw_edit(&db, &e3, &key, 3, Some(&e2), true, cutoff + 50).await;
        }

        // One prunable entity sorting after all 70 chain entities.
        insert_raw_edit(&db, "zz-1", "zz-prunable", 1, None, true, 100).await;
        insert_raw_edit(&db, "zz-2", "zz-prunable", 2, None, true, cutoff + 50).await;

        let deleted = prune_settled_batch(&db, cutoff, 100).await.unwrap();
        assert_eq!(
            deleted, 1,
            "cursor must advance past >=64 non-prunable 2-hop chains to prune zz-1"
        );

        let zz_remaining: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM content_edits WHERE content_key = 'zz-prunable' ORDER BY seq ASC",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(zz_remaining, vec!["zz-2"]);

        // All 70 * 3 = 210 chain edits stay intact.
        let chain_remaining: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM content_edits WHERE content_key LIKE 'chain-%'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(chain_remaining, 210);

        // Next batch reaches the end cleanly without livelocking.
        assert_eq!(prune_settled_batch(&db, cutoff, 100).await.unwrap(), 0);
    }
}
