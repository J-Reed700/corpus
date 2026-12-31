use crate::infrastructure::persistence::database as db;
use db::migrate::{library_state, refusal, LibraryState, Refusal};
use db::{older_library, safety_copy};
use sourcework_core::shared::error::{AppError, Result};
use std::path::{Path, PathBuf};

/// Opens the library at `db_path`, or makes a new one, and brings it up to
/// date. A library that has to change first is copied before it does.
pub async fn setup_database(db_path: PathBuf) -> Result<db::DatabaseConnection> {
    let mut conn = open(&db_path).await?;

    let update_failed = |error: AppError| AppError::Migration(update_failure(&db_path, &error));
    let state = library_state(conn.database())
        .await
        .map_err(update_failed)?;
    if state != LibraryState::Current {
        if let Some(refusal) = refusal(conn.database()).await.map_err(update_failed)? {
            return Err(AppError::Migration(refused(&db_path, refusal)));
        }
        // The file is copied as a whole, so nothing may have it open.
        conn.close().await?;
        match state {
            LibraryState::OlderSchema => older_library::convert(&db_path).await.map(drop),
            _ => safety_copy::keep_before_first_update(&db_path).await,
        }
        .map_err(update_failed)?;
        conn = open(&db_path).await?;
    }

    db::initialize_database(conn.database())
        .await
        .map_err(update_failed)?;
    Ok(conn)
}

/// Fails with what to tell the reader if this build can't open the closed
/// library at `db_path`, which is not changed. A damaged one is left to
/// [`setup_database`], which recovers it.
pub async fn refuse_unsupported(db_path: &Path) -> Result<()> {
    let refusal = async {
        let library = db::open_to_change(db_path).await?;
        let refusal = refusal(&library).await;
        library.close().await;
        refusal
    };
    match refusal.await {
        Ok(None) => Ok(()),
        Ok(Some(refusal)) => Err(AppError::Migration(refused(db_path, refusal))),
        Err(error) if db::connection::reports_corruption(&error.to_string()) => Ok(()),
        Err(error) => Err(AppError::Database(open_failure(db_path, &error))),
    }
}

async fn open(db_path: &Path) -> Result<db::DatabaseConnection> {
    db::DatabaseConnection::new(db_path.to_path_buf())
        .await
        .map_err(|error| AppError::Database(open_failure(db_path, &error)))
}

const KEEP_IT: &str = "Please don't delete or move this file: it is your library.";
const ASK_FOR_HELP: &str = "https://github.com/J-Reed700/sourcework/issues";

fn open_failure(db_path: &Path, error: &AppError) -> String {
    format!(
        "Sourcework could not open your library at:\n{}\n\n{KEEP_IT}\n\n\
         What to try:\n\
         - Quit any other copy of Sourcework or Lattice, then start Sourcework again\n\
         - Check that you can write to that folder, and that the disk is not full\n\
         - If it still won't open, ask for help at {ASK_FOR_HELP}\n\n\
         Error: {error}",
        db_path.display()
    )
}

fn update_failure(db_path: &Path, error: &AppError) -> String {
    format!(
        "Sourcework could not update your library. Nothing was lost: it is as it was before, at:\n{}\n\n\
         {KEEP_IT}\n\n\
         What to try:\n\
         - Free up disk space (Sourcework keeps a copy of the library before it changes it), then start Sourcework again\n\
         - If it still fails, ask for help at {ASK_FOR_HELP}\n\n\
         Error: {error}",
        db_path.display()
    )
}

fn refused(db_path: &Path, refusal: Refusal) -> String {
    let (reason, advice) = match refusal {
        Refusal::MadeByANewerBuild => (
            "Your library was last used by a newer version of Sourcework than this one.",
            "Install the latest version of Sourcework to open it.".to_owned(),
        ),
        Refusal::TooOld => (
            "Your library was made by a version of Lattice from before 16 September 2026, \
             which Sourcework can't open yet.",
            format!("Ask for help moving it over at {ASK_FOR_HELP}"),
        ),
    };
    format!(
        "{reason} Nothing was changed: it is still at:\n{}\n\n{KEEP_IT}\n\n{advice}",
        db_path.display()
    )
}

/// Opens an existing migrated database without running `sqlx::migrate!()`.
/// Verifies the file exists, that `_sqlx_migrations` has reached this binary's
/// latest embedded migration version, and that `hub_clients` is present so live
/// admin CLI commands never race migrations against a running `serve` or
/// desktop process.
pub async fn open_existing_database_no_migrate(db_path: PathBuf) -> Result<db::DatabaseConnection> {
    let conn = db::DatabaseConnection::open_existing_no_migrate(db_path.clone()).await?;
    let expected_version = db::migrate::latest_embedded_migration_version();
    let mut read = conn.database().begin_read().await?;
    let has_migrations_table: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations' LIMIT 1",
    )
    .fetch_optional(&mut *read)
    .await
    .map_err(|e| AppError::Database(format!("Failed to inspect migration metadata: {e}")))?;
    let applied_version: Option<i64> = if has_migrations_table.is_some() {
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&mut *read)
            .await
            .map_err(|e| AppError::Database(format!("Failed to read schema version: {e}")))?
    } else {
        None
    };
    let has_hub_clients: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'hub_clients' LIMIT 1",
    )
    .fetch_optional(&mut *read)
    .await
    .map_err(|e| AppError::Database(format!("Failed to verify hub schema: {e}")))?;
    read.commit().await?;
    if let Some(expected) = expected_version {
        match applied_version {
            Some(current) if current >= expected => {}
            Some(current) => {
                return Err(AppError::Migration(format!(
                    "Database schema version {current} in {} is behind binary migration {expected}; \
                     stop the running server or run `sourcework-hub serve` to migrate.",
                    db_path.display()
                )));
            }
            None => {
                return Err(AppError::Migration(format!(
                    "Database {} has no applied migrations (expected version {expected}); \
                     stop the running server or run `sourcework-hub serve` to migrate.",
                    db_path.display()
                )));
            }
        }
    }
    if has_hub_clients.is_none() {
        return Err(AppError::Migration(format!(
            "Memory Hub schema (`hub_clients`) is missing in {}. Start `sourcework-hub serve` or Sourcework once to apply migrations.",
            db_path.display()
        )));
    }
    Ok(conn)
}

#[cfg(test)]
mod tests;
