//! Keyset-paginated global Memory Workspace catalog queries, summary counts,
//! and provenance/revision-chain detail loading.

use crate::memory_folders::MemoryFolders;
use crate::memory_ledger::{
    memory_shared_space_sql, MEMORY_CURRENT_FILTER_SQL, MEMORY_EFFECTIVE_SCOPE_SQL,
};
use sourcework_core::domain::conversation::memory::compute_digest;
use sourcework_core::domain::memory_catalog::{
    MemoryCatalogCursor, MemoryCatalogQuery, MemoryLifecycleFilter, MemoryOriginKind,
    MemoryScopeFilter, MAX_MEMORY_CATALOG_PAGE_SIZE,
};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::stored_references::text_without_references;
use sourcework_runtime::persistence::Database;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Stream batch size when scanning for non-ASCII Unicode text matches.
const UNICODE_SCAN_BATCH_SIZE: usize = 250;
/// Whether a memory was pulled from a Hub. The same table also links memories
/// learned here to the copies a Hub accepted of them, which are not pulled.
const IS_PULLED_SQL: &str = "EXISTS(SELECT 1 FROM hub_pulled_memories pm \
     WHERE pm.local_memory_id = i.id AND pm.origin = 'hub')";
/// Anchor conversations of the memories typed on the Memory page.
const IS_MANUAL_SQL: &str = r"i.conversation_id LIKE 'manual\_memory:%' ESCAPE '\'";
/// Anchor conversations of the memories accepted from Hub clients.
const IS_HUB_INBOX_SQL: &str = r"i.conversation_id LIKE 'hub\_inbox:%' ESCAPE '\'";
/// Window in days for the "Expiring soon" lifecycle facet.
const EXPIRING_SOON_DAYS: i64 = 14;

#[derive(Debug, Clone)]
pub struct MemoryEvidenceRecord {
    pub message_id: String,
    pub sequence: i64,
    pub role: String,
    pub purpose: String,
    pub start_byte: u32,
    pub end_byte: u32,
    pub text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryCatalogItemRecord {
    pub id: String,
    pub conversation_id: String,
    pub conversation_title: String,
    pub is_system_ledger: bool,
    pub label: String,
    pub kind: String,
    pub state: String,
    /// Who can read it, with an inherited scope already resolved.
    pub scope: String,
    /// The space it is shared with; `None` unless `scope` is `space`.
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    /// The project it is shared with; `None` unless `scope` is `folder`.
    pub folder_root: Option<String>,
    pub folder_name: Option<String>,
    /// The course it is shared with; `None` unless `scope` is `course`.
    pub program_id: Option<String>,
    pub program_title: Option<String>,
    /// Sensitivity of the space it is shared with, or of its source chat's.
    pub space_sensitivity: String,
    pub origin: MemoryOriginKind,
    pub learned_at: String,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
    pub verified_at: Option<String>,
    pub forgotten: bool,
    pub superseded_by: Option<String>,
    pub evidence: Vec<MemoryEvidenceRecord>,
}

#[derive(Debug, Clone)]
pub struct MemoryCatalogPage {
    pub items: Vec<MemoryCatalogItemRecord>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryRevisionRecord {
    pub id: String,
    pub label: String,
    pub state: String,
    pub learned_at: String,
    pub superseded_by: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryDetailRecord {
    pub item: MemoryCatalogItemRecord,
    /// The chat it was learned in; `None` when no chat was.
    pub source: Option<MemorySourceRecord>,
    pub revisions: Vec<MemoryRevisionRecord>,
}

/// The chat a memory was learned in, and what that chat is about.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MemorySourceRecord {
    pub conversation_id: String,
    pub title: String,
    pub folder_root: Option<String>,
    #[sqlx(skip)]
    pub folder_name: Option<String>,
    pub review_id: Option<String>,
    pub program_id: Option<String>,
    pub program_title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryFolderCountRecord {
    pub root: String,
    pub name: String,
    pub active_count: u32,
}

#[derive(Debug, Clone)]
pub struct MemoryCourseCountRecord {
    pub program_id: String,
    pub title: String,
    pub active_count: u32,
}

#[derive(Debug, Clone)]
pub struct MemorySpaceCountRecord {
    pub space_id: String,
    pub space_name: String,
    pub sensitivity: String,
    pub active_count: u32,
}

/// What a memory can be shared with besides Personal and its own chat, by name
/// only: finding them reads no memories, so it is quick however many there are.
#[derive(Debug, Clone)]
pub struct MemoryTargetsRecord {
    pub spaces: Vec<MemorySpaceTargetRecord>,
    /// The projects in the Explorer.
    pub folders: Vec<MemoryFolderTargetRecord>,
    pub courses: Vec<MemoryCourseTargetRecord>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MemorySpaceTargetRecord {
    pub space_id: String,
    pub space_name: String,
    pub sensitivity: String,
}

#[derive(Debug, Clone)]
pub struct MemoryFolderTargetRecord {
    pub root: String,
    pub name: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MemoryCourseTargetRecord {
    pub program_id: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct MemorySummaryCountsRecord {
    pub active: u32,
    pub personal: u32,
    pub needs_verification: u32,
    pub expiring_soon: u32,
    pub archived: u32,
    pub by_space: Vec<MemorySpaceCountRecord>,
    /// Every project in the Explorer, and any other a memory is shared with.
    pub by_folder: Vec<MemoryFolderCountRecord>,
    pub by_course: Vec<MemoryCourseCountRecord>,
}

#[derive(sqlx::FromRow)]
struct CatalogRow {
    id: String,
    conversation_id: String,
    conversation_title: String,
    is_system_ledger: bool,
    label: String,
    kind: String,
    state: String,
    scope: String,
    space_id: Option<String>,
    space_name: Option<String>,
    folder_key: Option<String>,
    program_id: Option<String>,
    program_title: Option<String>,
    space_sensitivity: Option<String>,
    learned_at: String,
    valid_from: Option<String>,
    valid_until: Option<String>,
    verified_at: Option<String>,
    forgotten: bool,
    superseded_by: Option<String>,
    is_pulled: bool,
}

fn classify_origin(conversation_id: &str, is_pulled: bool) -> MemoryOriginKind {
    if is_pulled {
        MemoryOriginKind::HubPulled
    } else if conversation_id.starts_with("manual_memory:") {
        MemoryOriginKind::Manual
    } else if conversation_id.starts_with("hub_inbox:") {
        MemoryOriginKind::HubProposed
    } else {
        MemoryOriginKind::ChatExtracted
    }
}

/// SQL expression for the folder a memory is shared with, NULL when it is not
/// shared with one: the one chosen, or the one its chat is about.
fn shared_folder_sql() -> String {
    format!(
        "CASE WHEN {MEMORY_EFFECTIVE_SCOPE_SQL} = 'folder' \
         THEN COALESCE(a.scope_key, c.explorer_root) END"
    )
}

/// SQL expression for the course a memory is shared with, NULL when it is not
/// shared with one.
fn shared_course_sql() -> String {
    format!(
        "CASE WHEN {MEMORY_EFFECTIVE_SCOPE_SQL} = 'course' \
         THEN COALESCE(a.scope_key, c.program_id) END"
    )
}

/// The columns of [`CatalogRow`], ending before any `WHERE`.
fn select_catalog_rows() -> QueryBuilder<Sqlite> {
    QueryBuilder::new(format!(
        "SELECT i.id, i.conversation_id, c.title AS conversation_title, c.is_system_ledger, \
                i.label, i.kind, i.state, {MEMORY_EFFECTIVE_SCOPE_SQL} AS scope, \
                cs_shared.id AS space_id, cs_shared.name AS space_name, \
                {} AS folder_key, lp_shared.id AS program_id, lp_shared.title AS program_title, \
                COALESCE(cs_shared.sensitivity, cs.sensitivity) AS space_sensitivity, \
                i.created_at AS learned_at, a.valid_from, a.valid_until, a.verified_at, \
                COALESCE(a.forgotten, 0) AS forgotten, i.superseded_by, \
                {IS_PULLED_SQL} AS is_pulled \
         FROM conversation_memory_items i \
         JOIN conversations c ON c.id = i.conversation_id \
         LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id \
         LEFT JOIN conversation_spaces cs ON cs.id = c.space_id \
         LEFT JOIN conversation_spaces cs_shared ON cs_shared.id = {} \
         LEFT JOIN learning_programs lp_shared ON lp_shared.id = {}",
        shared_folder_sql(),
        memory_shared_space_sql(),
        shared_course_sql()
    ))
}

/// Lists global memory items using deterministic `(created_at DESC, id DESC)` keyset
/// pagination. Uses SQLite pushdown for ASCII text queries and cooperatively yielded
/// Rust Unicode case-insensitive streaming for non-ASCII queries.
pub async fn list_catalog(db: &Database, query: &MemoryCatalogQuery) -> Result<MemoryCatalogPage> {
    let page_size = query.page_size.clamp(1, MAX_MEMORY_CATALOG_PAGE_SIZE) as usize;
    let needle = query
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut read = db.begin_read().await?;
    let mut rows = if let Some(non_ascii) = needle.filter(|s| !s.is_ascii()) {
        scan_unicode_rows_on(&mut read, query, non_ascii, page_size).await?
    } else {
        fetch_catalog_rows_on(
            &mut read,
            query,
            needle,
            query.cursor.as_ref(),
            page_size + 1,
        )
        .await?
    };

    let has_more = rows.len() > page_size;
    rows.truncate(page_size);
    let next_cursor = if has_more {
        rows.last().map(|r| {
            MemoryCatalogCursor {
                created_at: r.learned_at.clone(),
                id: r.id.clone(),
            }
            .encode()
        })
    } else {
        None
    };

    let items = hydrate_rows_on(&mut read, rows).await?;
    read.commit().await?;
    Ok(MemoryCatalogPage { items, next_cursor })
}

async fn scan_unicode_rows_on(
    conn: &mut SqliteConnection,
    query: &MemoryCatalogQuery,
    needle: &str,
    page_size: usize,
) -> Result<Vec<CatalogRow>> {
    let needle_lower = needle.to_lowercase();
    let mut scan_cursor = query.cursor.clone();
    let mut matched: Vec<CatalogRow> = Vec::with_capacity(page_size + 1);

    loop {
        let batch = fetch_catalog_rows_on(
            conn,
            query,
            None,
            scan_cursor.as_ref(),
            UNICODE_SCAN_BATCH_SIZE,
        )
        .await?;
        let batch_len = batch.len();
        if let Some(last) = batch.last() {
            scan_cursor = Some(MemoryCatalogCursor {
                created_at: last.learned_at.clone(),
                id: last.id.clone(),
            });
        }
        for row in batch {
            if row.label.to_lowercase().contains(&needle_lower)
                || (!row.is_system_ledger
                    && row
                        .conversation_title
                        .to_lowercase()
                        .contains(&needle_lower))
            {
                matched.push(row);
                if matched.len() > page_size {
                    break;
                }
            }
        }
        if matched.len() > page_size || batch_len < UNICODE_SCAN_BATCH_SIZE {
            break;
        }
        tokio::task::yield_now().await;
    }

    Ok(matched)
}

async fn space_targets_on(conn: &mut SqliteConnection) -> Result<Vec<MemorySpaceTargetRecord>> {
    Ok(sqlx::query_as(
        "SELECT id AS space_id, name AS space_name, sensitivity FROM conversation_spaces \
         WHERE is_archived = 0 ORDER BY sort_order ASC, name ASC",
    )
    .fetch_all(conn)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

async fn course_targets_on(conn: &mut SqliteConnection) -> Result<Vec<MemoryCourseTargetRecord>> {
    Ok(sqlx::query_as(
        "SELECT id AS program_id, title FROM learning_programs ORDER BY title COLLATE NOCASE, id",
    )
    .fetch_all(conn)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// The order projects are listed in: by name, then by path.
fn project_order(name: &str, root: &str) -> (String, String) {
    (name.to_lowercase(), root.to_owned())
}

/// Everything a memory can be shared with, for the pickers.
pub async fn list_targets(db: &Database) -> Result<MemoryTargetsRecord> {
    let mut read = db.begin_read().await?;
    let spaces = space_targets_on(&mut read).await?;
    let courses = course_targets_on(&mut read).await?;
    let projects = MemoryFolders::load(&mut read).await?;
    read.commit().await?;

    let mut folders: Vec<MemoryFolderTargetRecord> = projects
        .listed_projects()
        .into_iter()
        .map(|root| MemoryFolderTargetRecord {
            name: projects.name_of(root),
            root: root.to_owned(),
        })
        .collect();
    folders.sort_by_cached_key(|folder| project_order(&folder.name, &folder.root));
    Ok(MemoryTargetsRecord {
        spaces,
        folders,
        courses,
    })
}

/// Memories that count alike: all current or all not, shared with the same thing.
#[derive(sqlx::FromRow)]
struct CountRow {
    is_current: bool,
    scope: String,
    /// The space, folder or course; NULL for a scope that is not one.
    target: Option<String>,
    memories: i64,
    unverified: i64,
    expiring: i64,
}

/// Loads live sidebar facet counts in a single read transaction.
///
/// Every memory has to be looked at, so they are all counted in one pass.
pub async fn get_summary_counts(db: &Database) -> Result<MemorySummaryCountsRecord> {
    let mut read = db.begin_read().await?;
    let counts_sql = format!(
        "SELECT is_current, scope, \
            CASE scope WHEN 'space' THEN COALESCE(scope_key, space_id) \
                WHEN 'folder' THEN COALESCE(scope_key, explorer_root) \
                WHEN 'course' THEN COALESCE(scope_key, program_id) END AS target, \
            COUNT(*) AS memories, \
            SUM(verified_at IS NULL) AS unverified, \
            SUM(valid_until IS NOT NULL \
                AND COALESCE(julianday(valid_until) <= julianday('now', ?), 0)) AS expiring \
         FROM (SELECT COALESCE(({MEMORY_CURRENT_FILTER_SQL}), 0) AS is_current, \
                      {MEMORY_EFFECTIVE_SCOPE_SQL} AS scope, a.scope_key, a.verified_at, \
                      a.valid_until, c.space_id, c.explorer_root, c.program_id \
               FROM conversation_memory_items i \
               JOIN conversations c ON c.id = i.conversation_id \
               LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id) \
         GROUP BY is_current, scope, target"
    );
    let rows: Vec<CountRow> = sqlx::query_as(sqlx::AssertSqlSafe(counts_sql))
        .bind(format!("+{EXPIRING_SOON_DAYS} days"))
        .fetch_all(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let spaces = space_targets_on(&mut read).await?;
    let courses = course_targets_on(&mut read).await?;
    let folders = MemoryFolders::load(&mut read).await?;
    read.commit().await?;

    let to_u32 = |v: i64| u32::try_from(v.max(0)).unwrap_or(u32::MAX);
    let (mut active, mut personal, mut unverified, mut expiring, mut archived) = (0, 0, 0, 0, 0);
    let mut by_target: HashMap<(&str, &str), i64> = HashMap::new();
    let mut by_project: BTreeMap<&str, i64> = folders
        .listed_projects()
        .into_iter()
        .map(|project| (project, 0))
        .collect();
    for row in &rows {
        if !row.is_current {
            archived += row.memories;
            continue;
        }
        active += row.memories;
        unverified += row.unverified;
        expiring += row.expiring;
        match (row.scope.as_str(), row.target.as_deref()) {
            ("personal", _) => personal += row.memories,
            ("folder", Some(folder)) => {
                *by_project.entry(folders.project_of(folder)).or_default() += row.memories;
            }
            (scope, Some(target)) => *by_target.entry((scope, target)).or_default() += row.memories,
            (_, None) => {}
        }
    }
    let held_by =
        |scope: &str, id: &str| to_u32(by_target.get(&(scope, id)).copied().unwrap_or_default());

    let mut by_folder: Vec<MemoryFolderCountRecord> = by_project
        .into_iter()
        .map(|(root, count)| MemoryFolderCountRecord {
            name: folders.name_of(root),
            root: root.to_owned(),
            active_count: to_u32(count),
        })
        .collect();
    by_folder.sort_by_cached_key(|folder| project_order(&folder.name, &folder.root));

    Ok(MemorySummaryCountsRecord {
        active: to_u32(active),
        personal: to_u32(personal),
        needs_verification: to_u32(unverified),
        expiring_soon: to_u32(expiring),
        archived: to_u32(archived),
        by_space: spaces
            .into_iter()
            .map(|space| MemorySpaceCountRecord {
                active_count: held_by("space", &space.space_id),
                space_id: space.space_id,
                space_name: space.space_name,
                sensitivity: space.sensitivity,
            })
            .collect(),
        by_folder,
        by_course: courses
            .into_iter()
            .map(|course| MemoryCourseCountRecord {
                active_count: held_by("course", &course.program_id),
                program_id: course.program_id,
                title: course.title,
            })
            .collect(),
    })
}

/// Loads full detail for one memory item, including resolved evidence spans and
/// its complete supersession revision chain (newest first).
pub async fn get_detail(db: &Database, memory_id: &str) -> Result<MemoryDetailRecord> {
    let mut read = db.begin_read().await?;
    let mut qb = select_catalog_rows();
    qb.push(" WHERE i.id = ").push_bind(memory_id.to_owned());
    let row = qb
        .build_query_as::<CatalogRow>()
        .fetch_optional(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    let Some(row) = row else {
        read.commit().await?;
        return Err(AppError::NotFound("Memory item not found".into()));
    };

    let revisions = load_revision_chain_on(&mut read, memory_id).await?;
    let source = load_source_on(&mut read, memory_id).await?;
    let mut hydrated = hydrate_rows_on(&mut read, vec![row]).await?;
    read.commit().await?;
    let item = hydrated
        .pop()
        .ok_or_else(|| AppError::NotFound("Memory item not found".into()))?;
    Ok(MemoryDetailRecord {
        item,
        source,
        revisions,
    })
}

/// The chat a memory was learned in. A correction made on the Memory page is
/// kept outside that chat, so the wordings it replaced say which one it was.
async fn load_source_on(
    conn: &mut SqliteConnection,
    memory_id: &str,
) -> Result<Option<MemorySourceRecord>> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut to_visit = VecDeque::from([memory_id.to_owned()]);
    while let Some(id) = to_visit.pop_front() {
        if !visited.insert(id.clone()) {
            continue;
        }
        // A tangent about code in a review is bound to the folder only; the
        // review it is shown in is its parent's.
        let found: Option<MemorySourceRecord> = sqlx::query_as(
            "SELECT c.id AS conversation_id, c.title, c.explorer_root AS folder_root, \
                    COALESCE(c.review_id, parent.review_id) AS review_id, \
                    c.program_id, p.title AS program_title \
             FROM conversation_memory_items i \
             JOIN conversations c ON c.id = i.conversation_id \
             LEFT JOIN conversations parent ON parent.id = c.tangent_parent_id \
             LEFT JOIN learning_programs p ON p.id = c.program_id \
             WHERE i.id = ? AND c.is_system_ledger = 0",
        )
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        if let Some(mut source) = found {
            if let Some(root) = &source.folder_root {
                source.folder_name = Some(MemoryFolders::load(&mut *conn).await?.name_of(root));
            }
            return Ok(Some(source));
        }
        let earlier: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM conversation_memory_items WHERE superseded_by = ? \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(&id)
        .fetch_all(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        to_visit.extend(earlier);
    }
    Ok(None)
}

async fn load_revision_chain_on(
    conn: &mut SqliteConnection,
    memory_id: &str,
) -> Result<Vec<MemoryRevisionRecord>> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut chain: Vec<MemoryRevisionRecord> = Vec::new();

    // Walk forward to the newest head first (cycle-guarded via `visited`).
    let mut head_id = memory_id.to_owned();
    loop {
        let next: Option<String> =
            sqlx::query_scalar("SELECT superseded_by FROM conversation_memory_items WHERE id = ?")
                .bind(&head_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(sourcework_runtime::persistence::PersistenceError::from)?
                .flatten();
        match next {
            Some(next_id) if !visited.contains(&next_id) && next_id != head_id => {
                visited.insert(head_id);
                head_id = next_id;
            }
            _ => break,
        }
    }

    // Walk backwards from newest head via predecessor links (`superseded_by = current`).
    // Memories that were merged share one successor, so a version can have several.
    visited.clear();
    let mut to_visit = VecDeque::from([head_id]);
    while let Some(id) = to_visit.pop_front() {
        if !visited.insert(id.clone()) {
            continue;
        }
        let row = sqlx::query(
            "SELECT id, label, state, created_at, superseded_by \
             FROM conversation_memory_items WHERE id = ?",
        )
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let Some(row) = row else { continue };
        chain.push(MemoryRevisionRecord {
            id: row.get("id"),
            label: row.get("label"),
            state: row.get("state"),
            learned_at: row.get("created_at"),
            superseded_by: row.get("superseded_by"),
        });
        let earlier: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM conversation_memory_items WHERE superseded_by = ? \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(&id)
        .fetch_all(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        to_visit.extend(earlier);
    }

    Ok(chain)
}

async fn fetch_catalog_rows_on(
    conn: &mut SqliteConnection,
    query: &MemoryCatalogQuery,
    ascii_needle: Option<&str>,
    cursor: Option<&MemoryCatalogCursor>,
    limit: usize,
) -> Result<Vec<CatalogRow>> {
    let mut qb = select_catalog_rows();
    qb.push(" WHERE 1 = 1");

    match query.lifecycle {
        MemoryLifecycleFilter::Active => {
            qb.push(format!(" AND {MEMORY_CURRENT_FILTER_SQL}"));
        }
        MemoryLifecycleFilter::NeedsVerification => {
            qb.push(format!(
                " AND {MEMORY_CURRENT_FILTER_SQL} AND a.verified_at IS NULL"
            ));
        }
        MemoryLifecycleFilter::ExpiringSoon => {
            qb.push(format!(
                " AND {MEMORY_CURRENT_FILTER_SQL} AND a.valid_until IS NOT NULL \
                  AND julianday(a.valid_until) <= julianday('now', "
            ))
            .push_bind(format!("+{EXPIRING_SOON_DAYS} days"))
            .push(")");
        }
        MemoryLifecycleFilter::Scheduled => {
            qb.push(
                " AND i.state = 'active' AND COALESCE(a.forgotten, 0) = 0 \
                  AND a.valid_from IS NOT NULL AND julianday(a.valid_from) > julianday('now')",
            );
        }
        MemoryLifecycleFilter::Expired => {
            qb.push(
                " AND i.state = 'active' AND COALESCE(a.forgotten, 0) = 0 \
                  AND a.valid_until IS NOT NULL AND julianday(a.valid_until) <= julianday('now')",
            );
        }
        MemoryLifecycleFilter::Forgotten => {
            qb.push(" AND COALESCE(a.forgotten, 0) = 1");
        }
        MemoryLifecycleFilter::Superseded => {
            qb.push(" AND i.state = 'superseded'");
        }
        MemoryLifecycleFilter::Archived => {
            // A row with an unreadable date is archived, as in the summary counts.
            qb.push(format!(
                " AND NOT COALESCE(({MEMORY_CURRENT_FILTER_SQL}), 0)"
            ));
        }
        MemoryLifecycleFilter::All => {}
    }

    if query.scope != MemoryScopeFilter::All {
        qb.push(format!(" AND {MEMORY_EFFECTIVE_SCOPE_SQL} = "))
            .push_bind(query.scope.as_str());
    }
    if let Some(space_id) = query.space_id.as_deref().filter(|s| !s.is_empty()) {
        qb.push(" AND cs_shared.id = ")
            .push_bind(space_id.to_owned());
    }
    if let Some(folder) = query.folder_root.as_deref().filter(|s| !s.is_empty()) {
        let folders = MemoryFolders::load(&mut *conn).await?;
        let project = serde_json::to_string(&folders.in_project(folders.project_of(folder)))?;
        qb.push(format!(
            " AND {} IN (SELECT value FROM json_each(",
            shared_folder_sql()
        ))
        .push_bind(project)
        .push("))");
    }
    if let Some(program_id) = query.program_id.as_deref().filter(|s| !s.is_empty()) {
        qb.push(" AND lp_shared.id = ")
            .push_bind(program_id.to_owned());
    }

    if !query.kinds.is_empty() {
        let kind_strs: Vec<&str> = query.kinds.iter().map(|k| k.as_str()).collect();
        let kinds_json = serde_json::to_string(&kind_strs)?;
        qb.push(" AND i.kind IN (SELECT value FROM json_each(")
            .push_bind(kinds_json)
            .push("))");
    }

    if !query.origins.is_empty() {
        qb.push(" AND (");
        for (idx, origin) in query.origins.iter().enumerate() {
            if idx > 0 {
                qb.push(" OR ");
            }
            qb.push(match origin {
                MemoryOriginKind::HubPulled => IS_PULLED_SQL.to_owned(),
                MemoryOriginKind::Manual => format!("({IS_MANUAL_SQL} AND NOT {IS_PULLED_SQL})"),
                MemoryOriginKind::HubProposed => {
                    format!("({IS_HUB_INBOX_SQL} AND NOT {IS_PULLED_SQL})")
                }
                MemoryOriginKind::ChatExtracted => format!(
                    "(NOT {IS_MANUAL_SQL} AND NOT {IS_HUB_INBOX_SQL} AND NOT {IS_PULLED_SQL})"
                ),
            });
        }
        qb.push(")");
    }

    if let Some(needle) = ascii_needle {
        let lower = needle.to_ascii_lowercase();
        qb.push(" AND (instr(lower(i.label), ")
            .push_bind(lower.clone())
            .push(") > 0 OR (c.is_system_ledger = 0 AND instr(lower(c.title), ")
            .push_bind(lower)
            .push(") > 0))");
    }

    if let Some(c) = cursor {
        qb.push(" AND (i.created_at < ")
            .push_bind(c.created_at.clone())
            .push(" OR (i.created_at = ")
            .push_bind(c.created_at.clone())
            .push(" AND i.id < ")
            .push_bind(c.id.clone())
            .push("))");
    }

    qb.push(" ORDER BY i.created_at DESC, i.id DESC LIMIT ")
        .push_bind(limit as i64);

    let rows = qb
        .build_query_as::<CatalogRow>()
        .fetch_all(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(rows)
}

async fn hydrate_rows_on(
    conn: &mut SqliteConnection,
    rows: Vec<CatalogRow>,
) -> Result<Vec<MemoryCatalogItemRecord>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let item_ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    #[derive(sqlx::FromRow)]
    struct EvidenceRow {
        item_id: String,
        message_id: String,
        sequence: i64,
        role: String,
        purpose: String,
        start_byte: i64,
        end_byte: i64,
        content_digest: String,
    }
    let evidence_rows: Vec<EvidenceRow> = sqlx::query_as(
        "SELECT e.item_id, e.message_id, e.sequence, e.role, e.purpose, \
                e.start_byte, e.end_byte, e.content_digest \
         FROM conversation_memory_evidence e \
         JOIN conversation_memory_items i ON i.id = e.item_id \
         JOIN conversation_messages m ON m.id = e.message_id AND m.conversation_id = i.conversation_id \
         WHERE e.item_id IN (SELECT value FROM json_each(?)) \
         ORDER BY e.item_id, e.ordinal",
    )
    .bind(serde_json::to_string(&item_ids)?)
    .fetch_all(&mut *conn)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    let message_ids: HashSet<&str> = evidence_rows
        .iter()
        .map(|e| e.message_id.as_str())
        .collect();
    let messages: Vec<(String, String, Option<String>)> = if message_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT id, content, metadata FROM conversation_messages \
             WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(&message_ids)?)
        .fetch_all(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?
    };

    let message_map: HashMap<String, (String, String)> = messages
        .into_iter()
        .map(|(id, content, metadata)| {
            let text = text_without_references(&content, metadata.as_deref()).into_owned();
            let digest = compute_digest(&text);
            (id, (text, digest))
        })
        .collect();

    let mut evidence_by_item: HashMap<String, Vec<MemoryEvidenceRecord>> = HashMap::new();
    for e in evidence_rows {
        let start = usize::try_from(e.start_byte).ok();
        let end = usize::try_from(e.end_byte).ok();
        let text = message_map
            .get(&e.message_id)
            .filter(|(_, digest)| *digest == e.content_digest)
            .and_then(|(content, _)| match (start, end) {
                (Some(s), Some(t)) => content.get(s..t).map(str::to_owned),
                _ => None,
            });
        evidence_by_item
            .entry(e.item_id)
            .or_default()
            .push(MemoryEvidenceRecord {
                message_id: e.message_id,
                sequence: e.sequence,
                role: e.role,
                purpose: e.purpose,
                start_byte: u32::try_from(e.start_byte.max(0)).unwrap_or(u32::MAX),
                end_byte: u32::try_from(e.end_byte.max(0)).unwrap_or(u32::MAX),
                text,
            });
    }

    let folders = if rows.iter().any(|r| r.folder_key.is_some()) {
        MemoryFolders::load(&mut *conn).await?
    } else {
        MemoryFolders::default()
    };

    Ok(rows
        .into_iter()
        .map(|r| {
            let project = r.folder_key.as_deref().map(|key| folders.project_of(key));
            let folder_name = project.map(|root| folders.name_of(root));
            let folder_root = project.map(str::to_owned);
            let origin = classify_origin(&r.conversation_id, r.is_pulled);
            let evidence = evidence_by_item.remove(&r.id).unwrap_or_default();
            MemoryCatalogItemRecord {
                id: r.id,
                conversation_id: r.conversation_id,
                conversation_title: r.conversation_title,
                is_system_ledger: r.is_system_ledger,
                label: r.label,
                kind: r.kind,
                state: r.state,
                scope: r.scope,
                space_id: r.space_id,
                space_name: r.space_name,
                folder_root,
                folder_name,
                program_id: r.program_id,
                program_title: r.program_title,
                space_sensitivity: r.space_sensitivity.unwrap_or_else(|| "personal".to_owned()),
                origin,
                learned_at: r.learned_at,
                valid_from: r.valid_from,
                valid_until: r.valid_until,
                verified_at: r.verified_at,
                forgotten: r.forgotten,
                superseded_by: r.superseded_by,
                evidence,
            }
        })
        .collect())
}
