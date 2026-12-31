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
use sourcework_core::shared::persistence::{open_to_change, Database};
use sqlx::{AssertSqlSafe, SqliteConnection};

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
    let mut moves = former::app_folders();
    let settings = match settings_file {
        Some(file) => tokio::fs::read(file).await.ok(),
        None => None,
    }
    .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    moves.extend(vault_to_follow(former::default_vault(), settings.as_ref()));
    if moves.is_empty() {
        return Ok(0);
    }
    update_paths_in(path, &moves).await
}

/// Rewrites former Lattice folder paths inside an archived `settings.json`
/// before restoring it onto a machine that has no local settings file yet.
pub fn update_paths_in_backup_settings(settings: &mut serde_json::Value) {
    let mut moves = former::app_folders();
    moves.extend(vault_to_follow(former::default_vault(), Some(settings)));
    if !moves.is_empty() {
        update_paths_in_json(settings, &moves);
    }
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
    for (table, column) in text_columns(&mut tx).await? {
        if !mentions_any(&mut tx, &table, &column, moves).await? {
            continue;
        }
        for folder in moves {
            changed += update_plain_column(&mut tx, &table, &column, folder).await?;
        }
        changed += update_json_column(&mut tx, &table, &column, moves).await?;
    }
    tx.commit().await?;
    Ok(changed)
}

async fn text_columns(tx: &mut SqliteConnection) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT t.name, c.name \
         FROM pragma_table_list AS t, pragma_table_info(t.name) AS c \
         WHERE t.schema = 'main' AND t.type = 'table' \
           AND t.name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND t.name <> '_sqlx_migrations' \
           AND upper(c.type) = 'TEXT' AND c.name <> ? \
         ORDER BY t.name, c.cid",
    )
    .bind(PROSE_COLUMN)
    .fetch_all(tx)
    .await?)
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
    Ok(query.fetch_one(tx).await?)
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
                    .await?
                    .rows_affected();
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(changed)
}

/// Rewrites moved folder paths stored as JSON strings inside JSON object/array
/// columns. Non-JSON text columns (prose, code, markdown) are never touched,
/// and escaped quotes inside JSON prose strings are never misinterpreted as
/// standalone path values.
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
    let mut select = sqlx::query_scalar::<_, String>(AssertSqlSafe(format!(
        "SELECT DISTINCT {q_column} FROM {q_table} \
         WHERE json_valid({q_column}) \
           AND substr(ltrim({q_column}), 1, 1) IN ('{{', '[') \
           AND ({any})"
    )));
    for name in names {
        select = select.bind(name);
    }
    let rows = select.fetch_all(&mut *tx).await?;
    let mut changed = 0;
    for raw in rows {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if !rewrite_json_value(&mut value, moves) {
            continue;
        }
        let updated = serde_json::to_string(&value).map_err(|error| {
            AppError::InternalError(format!("Could not write a path as JSON: {error}"))
        })?;
        let sql = format!("UPDATE {q_table} SET {q_column} = ?2 WHERE {q_column} = ?1");
        match sqlx::query(AssertSqlSafe(sql))
            .bind(&raw)
            .bind(&updated)
            .execute(&mut *tx)
            .await
        {
            Ok(done) => changed += done.rows_affected(),
            Err(err) if is_unique_violation(&err) => {
                tracing::warn!(
                    table,
                    column,
                    "Skipped duplicate moved JSON path during library rename"
                );
                let fallback =
                    format!("UPDATE OR IGNORE {q_table} SET {q_column} = ?2 WHERE {q_column} = ?1");
                changed += sqlx::query(AssertSqlSafe(fallback))
                    .bind(&raw)
                    .bind(&updated)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(changed)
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
        serde_json::Value::Array(items) => items.iter_mut().fold(false, |changed, item| {
            rewrite_json_value(item, moves) || changed
        }),
        serde_json::Value::Object(fields) => fields.values_mut().fold(false, |changed, field| {
            rewrite_json_value(field, moves) || changed
        }),
        _ => false,
    }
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
            r#"CREATE TABLE files (path TEXT PRIMARY KEY, meta TEXT) WITHOUT ROWID;
               CREATE TABLE uses (path TEXT REFERENCES files(path));
               CREATE TABLE messages (content TEXT, note TEXT, size INTEGER);
               INSERT INTO files VALUES
                 ('/Users/o''neil/.lattice', '{"root":"/Users/o''neil/.lattice","n":[{"p":"/Users/o''neil/.lattice/files/a \"b\".pdf"}]}'),
                 ('/Users/o''neil/.lattice/files/a.pdf', NULL),
                 ('/Users/o''neil/.lattice-old/a.pdf', '{"p":"/Users/o''neil/.lattice-old/a"}'),
                 ('/mnt/Users/o''neil/.lattice/a.pdf', '');
               INSERT INTO uses VALUES ('/Users/o''neil/.lattice/files/a.pdf');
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
        let used: String = sqlx::query_scalar("SELECT path FROM uses")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(used, "/Users/o'neil/.sourcework/files/a.pdf");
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
        let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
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
                columns.contains(&(table.to_string(), column.to_string())),
                "{table}.{column}"
            );
        }
        assert!(!columns
            .iter()
            .any(|(table, column)| table == "conversation_messages" && column == "content"));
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
