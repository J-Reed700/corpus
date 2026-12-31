//! Points a library database at folders that were moved.
//!
//! Paths are saved in many tables, some inside JSON, so the columns are read
//! from the schema rather than listed here, where the next one would be
//! forgotten. Only a value that starts with a moved folder changes, either a
//! whole column or a whole JSON string: a path somebody mentioned in a
//! sentence is their text. `content` columns are text throughout, and changing
//! a chat message would throw away what was remembered from it.

use std::path::{Path, MAIN_SEPARATOR};

use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::roots::former::{self, FolderMove};
use sourcework_runtime::persistence::{open_to_change, Database};
use sqlx::{AssertSqlSafe, SqliteConnection};

/// Rows held in memory at once while paths inside JSON are rewritten: a
/// library can have more JSON than fits.
const JSON_ROWS_PER_READ: i64 = 500;

/// Columns that hold prose, never a path.
const PROSE_COLUMN: &str = "content";

/// Rewrites every path in the database file at `path` that lies in a moved
/// folder: all of them, or on an error none. A path can be a key other tables
/// name, so foreign keys are off (as `open_to_change` leaves them) while each
/// side changes.
pub async fn update_paths_in(path: &Path, moves: &[FolderMove]) -> Result<u64> {
    if moves.is_empty() {
        return Ok(0);
    }
    let moves = expand_moves(moves);
    let db = open_to_change(path).await?;
    let outcome = update_paths(&db, &moves).await;
    db.close().await;
    outcome
}

/// [`update_paths_in`] for a backup about to replace the library: one made
/// while the app was called Lattice names folders that no longer exist.
/// `settings_file` is the one that will be in use with it, for whether the
/// notes are in the default folder.
pub async fn update_paths_in_backup(path: &Path, settings_file: Option<&Path>) -> Result<u64> {
    let settings = match settings_file {
        Some(file) => tokio::fs::read(file).await.ok(),
        None => None,
    }
    .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    update_paths_in(path, &moves_since_backup(settings.as_ref())).await
}

/// Rewrites former Lattice folder paths inside an archived `settings.json`
/// before restoring it onto a machine that has no local settings file yet.
pub fn update_paths_in_backup_settings(settings: &mut serde_json::Value) {
    let moves = moves_since_backup(Some(settings));
    update_paths_in_json(settings, &moves);
}

/// Every folder that may have moved since a backup with these settings.
fn moves_since_backup(settings: Option<&serde_json::Value>) -> Vec<FolderMove> {
    let mut moves = former::app_folders();
    moves.extend(former::id_folders());
    moves.extend(vault_to_follow(former::default_vault(), settings));
    moves
}

/// The default notes folder's move, if the notes really are where it leads: not
/// in a folder the user chose, and not left under the former name.
fn vault_to_follow(
    vault: Option<FolderMove>,
    settings: Option<&serde_json::Value>,
) -> Option<FolderMove> {
    vault.filter(|vault| !settings.is_some_and(names_a_vault) && !vault.from.join("notes").exists())
}

/// Whether the contents of `settings.json` say where the notes folder is.
pub fn names_a_vault(settings: &serde_json::Value) -> bool {
    settings
        .pointer("/settings/vault/vaultPath")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|path| !path.trim().is_empty())
}

fn expand_moves(moves: &[FolderMove]) -> Vec<FolderMove> {
    let mut expanded = Vec::with_capacity(moves.len());
    for folder in moves {
        if !expanded.contains(folder) {
            expanded.push(folder.clone());
        }
        if let Some(resolved) = folder.resolved() {
            if !expanded.contains(&resolved) {
                expanded.push(resolved);
            }
        }
    }
    expanded
}

async fn update_paths(db: &Database, moves: &[FolderMove]) -> Result<u64> {
    if moves.is_empty() {
        return Ok(0);
    }
    let mut tx = db.begin_write().await?;
    let mut changed = 0;
    for (table, column, has_rowid) in text_columns(&mut tx).await? {
        if !mentions_any(&mut tx, &table, &column, moves).await? {
            continue;
        }
        for folder in moves {
            changed += update_plain_column(&mut tx, &table, &column, folder).await?;
        }
        if has_rowid {
            changed += update_json_column(&mut tx, &table, &column, moves).await?;
        }
    }
    tx.commit().await?;
    Ok(changed)
}

/// Each text column with its table, and whether that table has a `rowid`.
async fn text_columns(tx: &mut SqliteConnection) -> Result<Vec<(String, String, bool)>> {
    Ok(sqlx::query_as(
        "SELECT t.name, c.name, t.wr = 0 \
         FROM pragma_table_list AS t, pragma_table_info(t.name) AS c \
         WHERE t.schema = 'main' AND t.type = 'table' \
           AND t.name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND t.name <> '_sqlx_migrations' \
           AND upper(c.type) = 'TEXT' AND c.name <> ? \
         ORDER BY t.name, c.cid",
    )
    .bind(PROSE_COLUMN)
    .fetch_all(tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

fn move_names(moves: &[FolderMove]) -> Vec<&str> {
    moves
        .iter()
        .filter_map(|folder| folder.from.file_name()?.to_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn mentions_clause(column: &str, count: usize) -> String {
    let pred = if cfg!(windows) {
        format!("instr(lower({column}), lower(?)) > 0")
    } else {
        format!("instr({column}, ?) > 0")
    };
    vec![pred; count].join(" OR ")
}

/// One pass over a column that most often holds no such path, in place of
/// several for each folder.
async fn mentions_any(
    tx: &mut SqliteConnection,
    table: &str,
    column: &str,
    moves: &[FolderMove],
) -> Result<bool> {
    let names = move_names(moves);
    if names.is_empty() {
        return Ok(false);
    }
    let (table, column) = (quoted(table), quoted(column));
    let any = mentions_clause(&column, names.len());
    let mut query = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM {table} WHERE {any})"
    )));
    for name in names {
        query = query.bind(name);
    }
    Ok(query
        .fetch_one(tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::Database(db_err)
            if matches!(db_err.code().as_deref(), Some("1555" | "2067"))
    )
}

fn path_variants(from: &str, to: &str) -> Vec<(String, String, char)> {
    let mut variants = vec![(from.to_string(), to.to_string(), MAIN_SEPARATOR)];
    if MAIN_SEPARATOR != '/' {
        let from_slash = from.replace(MAIN_SEPARATOR, "/");
        let to_slash = to.replace(MAIN_SEPARATOR, "/");
        if from_slash != from || to_slash != to {
            variants.push((from_slash, to_slash, '/'));
        }
    }
    variants
}

async fn update_plain_column(
    tx: &mut SqliteConnection,
    table: &str,
    column: &str,
    folder: &FolderMove,
) -> Result<u64> {
    let (from, to) = (text(&folder.from)?, text(&folder.to)?);
    let (q_table, q_column) = (quoted(table), quoted(column));
    let where_clause = if cfg!(windows) {
        format!(
            "lower({q_column}) = lower(?1) OR lower(substr({q_column}, 1, length(?1) + 1)) = lower(?1 || ?3)"
        )
    } else {
        format!("{q_column} = ?1 OR substr({q_column}, 1, length(?1) + 1) = ?1 || ?3")
    };
    let mut changed = 0;
    for (from_v, to_v, sep) in path_variants(from, to) {
        let sql = format!(
            "UPDATE {q_table} SET {q_column} = ?2 || substr({q_column}, length(?1) + 1) WHERE {where_clause}"
        );
        let result = sqlx::query(AssertSqlSafe(sql))
            .bind(&from_v)
            .bind(&to_v)
            .bind(sep.to_string())
            .execute(&mut *tx)
            .await;
        match result {
            Ok(done) => changed += done.rows_affected(),
            Err(err) if is_unique_violation(&err) => {
                tracing::warn!(
                    table,
                    column,
                    "Skipped duplicate moved path during library rename"
                );
                let fallback = format!(
                    "UPDATE OR IGNORE {q_table} SET {q_column} = ?2 || substr({q_column}, length(?1) + 1) WHERE {where_clause}"
                );
                changed += sqlx::query(AssertSqlSafe(fallback))
                    .bind(&from_v)
                    .bind(&to_v)
                    .bind(sep.to_string())
                    .execute(&mut *tx)
                    .await
                    .map_err(sourcework_runtime::persistence::PersistenceError::from)?
                    .rows_affected();
            }
            Err(err) => return Err(sourcework_runtime::persistence::db_err(err)),
        }
    }
    Ok(changed)
}

/// Rewrites the paths inside a column's JSON documents, in tables with a
/// `rowid`: `watched_files`, the one table without, holds none. Other text
/// (prose, code) is left alone, and so is a path quoted within a JSON string.
async fn update_json_column(
    tx: &mut SqliteConnection,
    table: &str,
    column: &str,
    moves: &[FolderMove],
) -> Result<u64> {
    let names = move_names(moves);
    if names.is_empty() {
        return Ok(0);
    }
    let (q_table, q_column) = (quoted(table), quoted(column));
    let any = mentions_clause(&q_column, names.len());
    let select = format!(
        "SELECT rowid, {q_column} FROM {q_table} \
         WHERE rowid > ? AND ({any}) AND json_valid({q_column}) \
           AND substr(ltrim({q_column}), 1, 1) IN ('{{', '[', '\"') \
         ORDER BY rowid LIMIT {JSON_ROWS_PER_READ}"
    );
    let update = format!("UPDATE {q_table} SET {q_column} = ? WHERE rowid = ?");
    let mut changed = 0;
    let mut after = i64::MIN;
    loop {
        let mut query = sqlx::query_as(AssertSqlSafe(select.clone())).bind(after);
        for name in &names {
            query = query.bind(*name);
        }
        let rows: Vec<(i64, String)> = query
            .fetch_all(&mut *tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let Some((last, _)) = rows.last() else {
            return Ok(changed);
        };
        after = *last;
        for (rowid, raw) in rows {
            let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            if !rewrite_json_value(&mut value, moves) {
                continue;
            }
            let updated = sqlx::query(AssertSqlSafe(update.clone()))
                .bind(value.to_string())
                .bind(rowid)
                .execute(&mut *tx)
                .await;
            match updated {
                Ok(done) => changed += done.rows_affected(),
                Err(error) if is_unique_violation(&error) => {
                    tracing::warn!(
                        table,
                        column,
                        "Left a path as it was: its new form is taken"
                    );
                }
                Err(error) => return Err(sourcework_runtime::persistence::db_err(error)),
            }
        }
    }
}

/// `value`, a JSON document, with every path in a moved folder pointing at
/// where the folder is now.
pub fn update_paths_in_json(value: &mut serde_json::Value, moves: &[FolderMove]) {
    if moves.is_empty() {
        return;
    }
    let expanded = expand_moves(moves);
    let _ = rewrite_json_value(value, &expanded);
}

fn rewrite_json_value(value: &mut serde_json::Value, moves: &[FolderMove]) -> bool {
    match value {
        serde_json::Value::String(path) => {
            if let Some(new) = moves
                .iter()
                .find_map(|folder| rewrite_path_string(path, folder))
            {
                *path = new;
                true
            } else {
                false
            }
        }
        serde_json::Value::Array(items) => rewrite_each(items.iter_mut(), moves),
        serde_json::Value::Object(fields) => rewrite_each(fields.values_mut(), moves),
        _ => false,
    }
}

fn rewrite_each<'a>(
    values: impl Iterator<Item = &'a mut serde_json::Value>,
    moves: &[FolderMove],
) -> bool {
    let mut changed = false;
    for value in values {
        changed |= rewrite_json_value(value, moves);
    }
    changed
}

fn rewrite_path_string(raw: &str, folder: &FolderMove) -> Option<String> {
    let (from, to) = (folder.from.to_str()?, folder.to.to_str()?);
    for (from_v, to_v, sep) in path_variants(from, to) {
        if let Some(rest) = strip_path_prefix(raw, &from_v, sep) {
            return Some(format!("{to_v}{rest}"));
        }
    }
    None
}

fn strip_path_prefix<'a>(raw: &'a str, from: &str, sep: char) -> Option<&'a str> {
    let matches_prefix = if cfg!(windows) {
        raw.get(..from.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(from))
    } else {
        raw.starts_with(from)
    };
    if !matches_prefix {
        return None;
    }
    let rest = raw.get(from.len()..)?;
    if rest.is_empty() || rest.starts_with(sep) {
        Some(rest)
    } else {
        None
    }
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| {
        AppError::FileSystem(format!("{} is not a readable folder name", path.display()))
    })
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::path::PathBuf;

    fn home_move() -> FolderMove {
        FolderMove {
            from: PathBuf::from("/Users/o'neil/.lattice"),
            to: PathBuf::from("/Users/o'neil/.sourcework"),
        }
    }

    async fn updated(insert: &str) -> (tempfile::TempDir, sqlx::SqlitePool, u64) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let open = || {
            SqlitePoolOptions::new().connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true),
            )
        };
        let pool = open().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(insert.to_string()))
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        update_paths_in(&path, &[home_move()]).await.unwrap();
        let again = update_paths_in(&path, &[home_move()]).await.unwrap();
        (dir, open().await.unwrap(), again)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn paths_in_a_moved_folder_change_and_nothing_else_does() {
        let (_dir, pool, again) = updated(
            r#"CREATE TABLE files (path TEXT PRIMARY KEY, meta TEXT);
               CREATE TABLE watched_files (path TEXT PRIMARY KEY) WITHOUT ROWID;
               CREATE TABLE uses (path TEXT REFERENCES files(path));
               CREATE TABLE messages (content TEXT, note TEXT, size INTEGER);
               INSERT INTO files VALUES
                 ('/Users/o''neil/.lattice', '{"root":"/Users/o''neil/.lattice","n":[{"p":"/Users/o''neil/.lattice/files/a \"b\".pdf"}]}'),
                 ('/Users/o''neil/.lattice/files/a.pdf', NULL),
                 ('/Users/o''neil/.lattice-old/a.pdf', '{"p":"/Users/o''neil/.lattice-old/a"}'),
                 ('/mnt/Users/o''neil/.lattice/a.pdf', '');
               INSERT INTO uses VALUES ('/Users/o''neil/.lattice/files/a.pdf');
               INSERT INTO watched_files VALUES ('/Users/o''neil/.lattice/files/a.pdf');
               INSERT INTO messages VALUES ('/Users/o''neil/.lattice/files/a.pdf', 'see /Users/o''neil/.lattice/files', 1);"#,
        )
        .await;
        assert_eq!(again, 0, "a second run finds nothing left to change");
        let files: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT path, meta FROM files ORDER BY path")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            files,
            [
                (
                    "/Users/o'neil/.lattice-old/a.pdf",
                    Some(r#"{"p":"/Users/o'neil/.lattice-old/a"}"#)
                ),
                (
                    "/Users/o'neil/.sourcework",
                    Some(
                        r#"{"root":"/Users/o'neil/.sourcework","n":[{"p":"/Users/o'neil/.sourcework/files/a \"b\".pdf"}]}"#
                    )
                ),
                ("/Users/o'neil/.sourcework/files/a.pdf", None),
                ("/mnt/Users/o'neil/.lattice/a.pdf", Some("")),
            ]
            .map(|(path, meta)| (path.to_string(), meta.map(str::to_string)))
        );
        for table in ["uses", "watched_files"] {
            let used: String =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT path FROM {table}")))
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(used, "/Users/o'neil/.sourcework/files/a.pdf", "{table}");
        }
        let message: (String, String) = sqlx::query_as("SELECT content, note FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(message.0, "/Users/o'neil/.lattice/files/a.pdf");
        assert_eq!(message.1, "see /Users/o'neil/.lattice/files");
    }

    /// Windows writes the separators in a JSON string twice.
    #[tokio::test]
    async fn a_path_in_json_changes_with_this_systems_separators() {
        let folder = home_move();
        let saved = |root: &Path| {
            serde_json::json!({ "p": root.join("files").join("a.pdf"), "root": root }).to_string()
        };
        let (_dir, pool, again) = updated(&format!(
            "CREATE TABLE files (meta TEXT); INSERT INTO files VALUES ('{}');",
            saved(&folder.from).replace('\'', "''")
        ))
        .await;
        assert_eq!(again, 0, "a second run finds nothing left to change");
        let meta: String = sqlx::query_scalar("SELECT meta FROM files")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(meta, saved(&folder.to));
    }

    /// Triggers and checks in the real schema must let the update through.
    #[tokio::test]
    async fn the_real_schema_accepts_the_update() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let moves = [home_move()];
        let path = moves[0].from.join("files").join("a.pdf");
        sqlx::query("INSERT INTO watched_files (path, size_bytes, modified_ms) VALUES (?, 1, 1)")
            .bind(path.to_str().unwrap())
            .execute(&pool)
            .await
            .unwrap();
        let changed = update_paths(&Database::new(pool.clone()), &moves)
            .await
            .unwrap();
        assert_eq!(changed, 1);
        let columns = text_columns(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        for (table, column) in [
            ("documents", "file_path"),
            ("models", "storage_path"),
            ("model_files", "file_path"),
            ("conversation_messages", "metadata"),
        ] {
            assert!(
                columns.contains(&(table.to_string(), column.to_string(), true)),
                "{table}.{column}"
            );
        }
        assert!(!columns
            .iter()
            .any(|(table, column, _)| table == "conversation_messages" && column == "content"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn json_paths_change_in_every_batch_of_rows() {
        let rows = JSON_ROWS_PER_READ * 2 + 1;
        let (_dir, pool, again) = updated(&format!(
            "CREATE TABLE notes (meta TEXT);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows})
             INSERT INTO notes SELECT json_object('i', i, 'p', '/Users/o''neil/.lattice/f') FROM n;
             INSERT INTO notes VALUES ('\"/Users/o''neil/.lattice/f\"');"
        ))
        .await;
        assert_eq!(again, 0);
        let moved: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM notes WHERE instr(meta, '\"/Users/o''neil/.sourcework/f\"') > 0",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(moved, rows + 1);
    }

    #[test]
    fn paths_in_settings_change_wherever_they_are() {
        let moves = [home_move()];
        let old = moves[0].from.join("models");
        let mut value = serde_json::json!({
            "a": [{ "path": old }], "home": moves[0].from, "said": "in ~/.lattice", "n": 3
        });
        update_paths_in_json(&mut value, &moves);
        assert_eq!(
            value,
            serde_json::json!({
                "a": [{ "path": moves[0].to.join("models") }], "home": moves[0].to,
                "said": "in ~/.lattice", "n": 3
            })
        );
    }

    #[test]
    fn a_backup_follows_the_notes_only_where_they_went() {
        let home = tempfile::tempdir().unwrap();
        let vault = FolderMove {
            from: home.path().join("Lattice"),
            to: home.path().join("Sourcework"),
        };
        let settings = |path: &str| serde_json::json!({"settings": {"vault": {"vaultPath": path}}});
        let follow = |settings: Option<&serde_json::Value>| {
            vault_to_follow(Some(vault.clone()), settings).is_some()
        };
        assert!(follow(None));
        assert!(follow(Some(&settings(" "))));
        assert!(!follow(Some(&settings("/notes"))));
        // An unrelated ~/Lattice folder without `notes/` does not block backup path updates.
        std::fs::create_dir(&vault.from).unwrap();
        assert!(follow(None));
        std::fs::create_dir(vault.from.join("notes")).unwrap();
        assert!(!follow(None), "the notes were left where they are");
    }

    #[tokio::test]
    async fn empty_moves_list_is_a_clean_noop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query("CREATE TABLE files (path TEXT); INSERT INTO files VALUES ('/a');")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        assert_eq!(update_paths_in(&path, &[]).await.unwrap(), 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn quoted_paths_in_prose_and_escaped_json_strings_are_untouched() {
        let (_dir, pool, again) = updated(
            r#"CREATE TABLE notes (summary TEXT, meta TEXT);
               INSERT INTO notes VALUES (
                 'Run `ls "/Users/o''neil/.lattice/files/a.pdf"` to inspect',
                 '{"note":"see \"/Users/o''neil/.lattice/files/a.pdf\"","path":"/Users/o''neil/.lattice/files/a.pdf"}'
               );"#,
        )
        .await;
        assert_eq!(again, 0);
        let (summary, meta): (String, String) = sqlx::query_as("SELECT summary, meta FROM notes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            summary,
            r#"Run `ls "/Users/o'neil/.lattice/files/a.pdf"` to inspect"#
        );
        let parsed: serde_json::Value = serde_json::from_str(&meta).unwrap();
        assert_eq!(
            parsed["note"],
            r#"see "/Users/o'neil/.lattice/files/a.pdf""#
        );
        assert_eq!(parsed["path"], "/Users/o'neil/.sourcework/files/a.pdf");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unique_path_collisions_do_not_abort_migration() {
        let (_dir, pool, _again) = updated(
            r#"CREATE TABLE watched (path TEXT PRIMARY KEY);
               INSERT INTO watched VALUES
                 ('/Users/o''neil/.sourcework/files/a.pdf'),
                 ('/Users/o''neil/.lattice/files/a.pdf'),
                 ('/Users/o''neil/.lattice/files/b.pdf');"#,
        )
        .await;
        let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM watched ORDER BY path")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(paths.contains(&"/Users/o'neil/.sourcework/files/a.pdf".to_string()));
        assert!(paths.contains(&"/Users/o'neil/.sourcework/files/b.pdf".to_string()));
    }
}
