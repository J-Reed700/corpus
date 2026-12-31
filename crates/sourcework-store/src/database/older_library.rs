//! Opening a library from 16 to 20 September 2026.
//!
//! The first migration was edited in place while the app was a few days old,
//! so those libraries have tables that no later migration expects. This one is
//! copied, row by row, into a new database with today's first schema, and the
//! ordinary migrations take it from there. The original is only read, and is
//! kept among the backups.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sourcework_core::shared::error::{AppError, Result, ResultExt};
use sourcework_core::shared::fs::held_files::{remove_closed_file, rename_closed_file};
use sourcework_runtime::persistence::{Database, PersistenceError, WriteTx};
use sqlx::sqlite::{SqliteAutoVacuum, SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::AssertSqlSafe;

use super::migrate::{create_first_schema, run_migrations};
use super::safety_copy;

pub(super) const FIRST_MIGRATION: i64 = 20260916000000;

/// The SHA-384 of each earlier text of the first migration, LF and CRLF.
const EARLIER_CHECKSUMS: [&str; 10] = [
    "bc1e1509d4e9d4c46d52bc87e8a87e9392f26fa2d628eba3976ea3cc2de4a42b7df53820d338c87e51aa47aee66863e0",
    "c52c2d627e82e1f38a6480001f920e0b26d096154ad155d3c9540734b6e8946d577226c4a408c2b52d465123998621ff",
    "72980c05e60dce77f47c86e5e9e88756ea9ce3c8f2065612861b44d8f198dffc2c43ee40d67c29079f9a374770d8d946",
    "3439dd64c9aaa034cb4ab476e9c84bfe87f6b90452484f4c0202d306e15d2ac8ced396d765055cf3f7e27539f16d8fa6",
    "1599c7f8c20c1ecd1eb20d08b9de554f90034eccdac3337bd5206a79b12982f022ad9ffb46948190813b4e216f533c0c",
    "6ac85f0f2ae49c20a1baa698fe4e0d375d921353f7285266af9cb2138135241406719d5404743e4fb1ed9e53921b9ba2",
    "8a1fb5ac3c542edfd7f148e30c628188f3f0b45b5242bfe83523fb3976ffd2057112ee2ce16c9fcd93c6c272a6709476",
    "6d53e2664631bbf00cc8487579a26f2c71c96c074211051cd402d86ff5653ec63cd3976af69d1cf76eaee56969d662b9",
    "27e5e3b2f1e314f28bfde76e1e465885a01eda3e68db99d6fe6a4aab6dadbfe6739780e69d608062ed6e127528f2a650",
    "a4303e8e049595e1939ddecd4daa61b9424286320d073eb123505349e23c9bc5f42487d94f55a0fe3a19eec783d7f1b2",
];

const KEPT_ORIGINAL: &str = "before-conversion.db";
/// Where the new database is made, beside the one it replaces.
const UNFINISHED: &str = "library-conversion.db";

/// Tables the new schema fills itself. The search indexes over passages and
/// chats are made again by later migrations.
const NOT_COPIED: [&str; 5] = [
    "_sqlx_migrations",
    "schema_version",
    "chunks_fts",
    "chunks_trigram",
    "conversation_search_fts",
];

pub(super) fn is_older_schema(version: i64, checksum: &[u8]) -> bool {
    version == FIRST_MIGRATION && EARLIER_CHECKSUMS.contains(&hex::encode(checksum).as_str())
}

/// Puts a converted copy in the place of the closed library at `db_path`, with
/// every migration applied, and returns where the original is kept. Until the
/// copy is complete the library is as it was.
pub async fn convert(db_path: &Path) -> Result<PathBuf> {
    tracing::info!(library = %db_path.display(), "Converting a library with an older schema");
    safety_copy::into_one_file(db_path).await?;
    let unfinished = db_path.with_file_name(UNFINISHED);
    remove_database(&unfinished).await?;
    if let Err(error) = fill(&unfinished, db_path).await {
        if let Err(leftover) = remove_database(&unfinished).await {
            tracing::warn!(error = %leftover, "Could not remove an unfinished conversion");
        }
        return Err(error);
    }

    let kept = safety_copy::keep_as(db_path, KEPT_ORIGINAL).await?;
    rename_closed_file(unfinished, db_path.to_path_buf())
        .await
        .context("Could not put the converted library in place")?;
    tracing::info!(original = %kept.display(), "Converted the library; the original is kept");
    Ok(kept)
}

async fn fill(new: &Path, original: &Path) -> Result<()> {
    let db = create(new).await?;
    let filled = async {
        copy_library(&db, original).await?;
        run_migrations(&db).await
    }
    .await;
    db.close().await;
    filled
}

/// One file while it is made, and foreign keys off so that tables can be
/// copied in any order.
async fn create(path: &Path) -> Result<Database> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5))
        .auto_vacuum(SqliteAutoVacuum::Incremental)
        .journal_mode(SqliteJournalMode::Delete)
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(PersistenceError::from)?;
    Ok(Database::new(pool))
}

async fn copy_library(db: &Database, original: &Path) -> Result<()> {
    let original = original.to_str().ok_or_else(|| {
        AppError::FileSystem(format!("{} is not a readable path", original.display()))
    })?;
    let mut tx = db.begin_write().await?;
    create_first_schema(&mut tx).await?;
    sqlx::query("ATTACH DATABASE ?1 AS original")
        .bind(original)
        .execute(&mut *tx)
        .await
        .map_err(PersistenceError::from)?;

    // Triggers would index and count each row as if it had just been written.
    let triggers: Vec<(String, String)> =
        sqlx::query_as("SELECT name, sql FROM main.sqlite_master WHERE type = 'trigger'")
            .fetch_all(&mut *tx)
            .await
            .map_err(PersistenceError::from)?;
    for (name, _) in &triggers {
        sqlx::query(AssertSqlSafe(format!("DROP TRIGGER main.\"{name}\"")))
            .execute(&mut *tx)
            .await
            .map_err(PersistenceError::from)?;
    }
    for table in shared_tables(&mut tx).await? {
        copy_table(&mut tx, &table).await?;
    }
    for (_, sql) in triggers {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map_err(PersistenceError::from)?;
    }
    tx.commit().await?;
    Ok(())
}

/// The tables of the new schema that the original has too, without the ones a
/// search index keeps for itself.
async fn shared_tables(tx: &mut WriteTx) -> Result<Vec<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT new.name FROM pragma_table_list AS new \
         JOIN pragma_table_list AS old ON old.schema = 'original' AND old.name = new.name \
         WHERE new.schema = 'main' AND new.type IN ('table', 'virtual') \
           AND new.name NOT LIKE 'sqlite~_%' ESCAPE '~' \
         ORDER BY new.name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(PersistenceError::from)?;
    Ok(tables
        .into_iter()
        .filter(|table| !NOT_COPIED.contains(&table.as_str()))
        .collect())
}

async fn copy_table(tx: &mut WriteTx, table: &str) -> Result<()> {
    let columns = |schema: &'static str| {
        sqlx::query_scalar::<_, String>("SELECT name FROM pragma_table_info(?1, ?2)")
            .bind(table)
            .bind(schema)
    };
    let theirs: HashSet<String> = columns("original")
        .fetch_all(&mut **tx)
        .await
        .map_err(PersistenceError::from)?
        .into_iter()
        .collect();
    let (names, values): (Vec<String>, Vec<String>) = columns("main")
        .fetch_all(&mut **tx)
        .await
        .map_err(PersistenceError::from)?
        .into_iter()
        .filter_map(|column| {
            let value = match new_value(table, &column) {
                Some(value) => value.to_owned(),
                None if theirs.contains(&column) => format!("original.\"{table}\".\"{column}\""),
                None => return None,
            };
            Some((format!("\"{column}\""), value))
        })
        .unzip();

    // The first migration puts its own rows in some tables; the original has
    // them as the user left them.
    sqlx::query(AssertSqlSafe(format!("DELETE FROM main.\"{table}\"")))
        .execute(&mut **tx)
        .await
        .map_err(PersistenceError::from)?;
    sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO main.\"{table}\" ({}) SELECT {} FROM original.\"{table}\" ORDER BY original.\"{table}\".rowid",
        names.join(", "),
        values.join(", "),
    )))
    .execute(&mut **tx)
    .await
    .map_err(|error| AppError::Database(format!("Could not copy {table}: {error}")))?;
    Ok(())
}

/// What goes in a column that the original lacks, or whose rules have changed.
fn new_value(table: &str, column: &str) -> Option<&'static str> {
    Some(match (table, column) {
        // Messages are numbered in the order the app used to show them.
        ("conversation_messages", "sequence") => {
            "ROW_NUMBER() OVER (PARTITION BY conversation_id ORDER BY created_at, original.conversation_messages.rowid)"
        }
        ("conversations", "next_message_sequence") => {
            "1 + (SELECT COUNT(*) FROM original.conversation_messages AS message \
             WHERE message.conversation_id = original.conversations.id)"
        }
        // An item a cancelled import never got to.
        ("batch_job_items", "status") => {
            "CASE status WHEN 'skipped' THEN 'cancelled' ELSE status END"
        }
        // Without a recorded identity a local model cannot be the active one.
        // A later migration removes these models, whose format is not used now.
        ("models", "is_active_for_embedding") => {
            "is_active_for_embedding AND storage_kind = 'remote_ollama'"
        }
        _ => return None,
    })
}

async fn remove_database(path: &Path) -> Result<()> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match remove_closed_file(PathBuf::from(name)).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).context("Could not clear an unfinished conversion")
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
