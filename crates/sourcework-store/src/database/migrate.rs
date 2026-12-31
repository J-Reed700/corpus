//! Database migration utilities for upgrading existing databases
//!
//! This module provides a simple wrapper around sqlx's migration functionality.
//! Migrations are automatically discovered from the migrations/ directory.
//!
//! The first of them holds the whole schema as it was at the end of 2026. A
//! library that began with the migrations it replaced runs the ones it lacks,
//! and is then recorded as having begun with the new one.

use sha2::{Digest, Sha384};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_runtime::persistence::earlier_migrations::earlier_migrations;
use sourcework_runtime::persistence::{Database, PersistenceError, WriteTx};
use sqlx::migrate::{Migration, Migrator};
use sqlx::SqliteConnection;
use std::borrow::Cow;
use std::collections::HashMap;

use super::older_library;

fn embedded_migrator() -> Migrator {
    sqlx::migrate!("../sourcework-desktop/migrations")
}

/// Latest embedded non-down migration version bundled into this binary.
pub fn latest_embedded_migration_version() -> Option<i64> {
    embedded_migrator()
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
        .map(|migration| migration.version)
        .max()
}

/// Run all pending migrations from the migrations/ directory
///
/// This function uses sqlx::migrate!() to automatically discover and run
/// migration files from the migrations/ directory at compile time. Stored
/// checksums that differ from the embedded ones only in line endings are
/// reconciled first. It is all one write unit: a start that fails changes nothing.
pub async fn run_migrations(db: &Database) -> Result<()> {
    let _ = run_migrations_reporting(db).await?;
    Ok(())
}

/// Same as [`run_migrations`], returning `true` if a migration write pass ran
/// and `false` when the database was already up to date (skipping the write
/// transaction and redundant `PRAGMA optimize` on steady-state startups).
pub async fn run_migrations_reporting(db: &Database) -> Result<bool> {
    tracing::info!("Starting database migrations...");

    let migrator = embedded_migrator();
    if is_up_to_date(&applied_migrations(db).await?, &migrator) {
        tracing::info!("All migrations completed successfully");
        return Ok(false);
    }

    let mut tx = db.begin_write().await?;
    let mut reconciled = Vec::new();
    if let Some(first) = migrator.iter().min_by_key(|migration| migration.version) {
        if began_earlier(&mut tx, first).await? {
            let earlier = earlier_migrations();
            reconciled = reconcile_line_endings(&mut tx, &earlier).await?;
            apply(&mut tx, &earlier).await?;
            record_as_only(&mut tx, first).await?;
        }
    }
    reconciled.extend(reconcile_line_endings(&mut tx, &migrator).await?);
    apply(&mut tx, &migrator).await?;

    // Migrations may create or change indexes; let SQLite refresh only the
    // planner statistics that its bounded optimizer considers useful.
    sqlx::query("PRAGMA optimize")
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;

    for version in reconciled {
        tracing::info!(
            version,
            "Migration checksum updated to this build's line endings"
        );
    }
    tracing::info!("All migrations completed successfully");
    Ok(true)
}

async fn apply(tx: &mut WriteTx, migrator: &Migrator) -> Result<()> {
    migrator
        .run_direct(None, &mut **tx, false)
        .await
        .map_err(|error| {
            let error_text = error.to_string();
            tracing::error!("Migration failed: {}", error_text);
            AppError::Database(format!("Migration failed: {}", error_text))
        })
}

/// Whether the library began with migrations from before `first`.
async fn began_earlier(tx: &mut WriteTx, first: &Migration) -> Result<bool> {
    if !has_migrations_table(tx).await? {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version < ?1)")
            .bind(first.version)
            .fetch_one(&mut **tx)
            .await
            .map_err(PersistenceError::from)?,
    )
}

/// Records `first` in place of the migrations that led to the same schema.
async fn record_as_only(tx: &mut WriteTx, first: &Migration) -> Result<()> {
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version < ?1")
        .bind(first.version)
        .execute(&mut **tx)
        .await
        .map_err(PersistenceError::from)?;
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (?1, ?2, TRUE, ?3, 0)",
    )
    .bind(first.version)
    .bind(&*first.description)
    .bind(&*first.checksum)
    .execute(&mut **tx)
    .await
    .map_err(PersistenceError::from)?;
    Ok(())
}

/// Whether a library that records `applied` needs nothing from `migrator`: it has
/// exactly the embedded non-down migrations, each succeeded and with a byte-identical
/// checksum. Any missing, extra, failed, or checksum-differing row returns `false` so
/// the full transactional reconciliation + `sqlx::migrate` path runs.
fn is_up_to_date(applied: &[AppliedMigration], migrator: &Migrator) -> bool {
    let stored: HashMap<i64, &AppliedMigration> =
        applied.iter().map(|row| (row.version, row)).collect();

    let mut expected_count = 0usize;
    for migration in migrator
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
    {
        expected_count += 1;
        let Some(row) = stored.get(&migration.version) else {
            return false;
        };
        if !row.success || row.checksum.as_slice() != &*migration.checksum {
            return false;
        }
    }

    stored.len() == expected_count
}

async fn has_migrations_table(connection: &mut SqliteConnection) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')",
    )
    .fetch_one(connection)
    .await
    .map_err(PersistenceError::from)?)
}

/// Rewrites the stored checksum of an applied migration to the embedded one when it is the
/// checksum of the same SQL with the other line endings, and returns the versions it rewrote.
/// Any other difference is left for sqlx to refuse. Does nothing before `_sqlx_migrations`
/// exists.
pub(crate) async fn reconcile_line_endings(
    tx: &mut WriteTx,
    migrator: &Migrator,
) -> Result<Vec<i64>> {
    if !has_migrations_table(tx).await? {
        return Ok(Vec::new());
    }

    let stored: HashMap<i64, Vec<u8>> =
        sqlx::query_as::<_, (i64, Vec<u8>)>("SELECT version, checksum FROM _sqlx_migrations")
            .fetch_all(&mut **tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?
            .into_iter()
            .collect();

    let mut reconciled = Vec::new();
    for migration in migrator
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
    {
        let Some(checksum) = stored.get(&migration.version) else {
            continue;
        };
        if checksum.as_slice() == &*migration.checksum
            || (!is_line_ending_variant(checksum, migration.sql.as_str())
                && !is_known_superseded_checksum(migration.version, checksum))
        {
            continue;
        }
        let updated = sqlx::query(
            "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = ?2 AND checksum = ?3",
        )
        .bind(&*migration.checksum)
        .bind(migration.version)
        .bind(checksum.as_slice())
        .execute(&mut **tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        if updated.rows_affected() == 1 {
            reconciled.push(migration.version);
        }
    }
    Ok(reconciled)
}

/// Whether `checksum` is the SHA-384 of `sql` with every line ending LF or with every one CRLF.
fn is_line_ending_variant(checksum: &[u8], sql: &str) -> bool {
    let lf = sql.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    [lf, crlf]
        .iter()
        .any(|variant| Sha384::digest(variant.as_bytes()).as_slice() == checksum)
}

/// A migration that was edited after some builds had applied it, with the
/// SHA-384 of its earlier texts (LF and CRLF).
///
/// Only edits that leave an updated library with the same schema belong here:
/// its row is brought up to date and it opens. Any other checksum is refused.
struct EditedMigration {
    version: i64,
    earlier_checksums: &'static [&'static str],
}

const EDITED_MIGRATIONS: &[EditedMigration] = &[
    // `established_fact_kind`: now keeps `conversation_memory_evidence` across
    // its `DROP TABLE`.
    EditedMigration {
        version: 20260921000000,
        earlier_checksums: &[
            "2b8fa3ec9eac3bd99568071e6a9ef6456ad4de87e781e9151154d6694dfbd7cda57439ced3430abd046734f7d5554c97",
            "840b4a538808d0df1e7fc8687cee5fea1c6cfcb4a7ce3f6272bbe9927570d4d0ab2c910d35434bf22587402513813904",
        ],
    },
    // `quizzes_and_tests`: now also takes a CHECK out of a table made with
    // CRLF line endings. Where the earlier text could not, it failed whole and
    // left no row, so a library that has the row has the same schema.
    EditedMigration {
        version: 20261024120000,
        earlier_checksums: &[
            "ab4bea58dbd0d5f6c80a3d8a2c1467dd5cfb643d3e69aabb78423ab502e6b3a29f36eb8f12609c2bff6b2de63f6ba2e4",
            "3eb2957273c01a74ca26a07f18281126a35d3bee70f322452115f7379395d8264e837f48ccc4431faaf0fc821e7f5ca7",
        ],
    },
];

fn is_known_superseded_checksum(version: i64, checksum: &[u8]) -> bool {
    let checksum = hex::encode(checksum);
    EDITED_MIGRATIONS.iter().any(|edited| {
        edited.version == version && edited.earlier_checksums.contains(&checksum.as_str())
    })
}

/// What opening a library with this build takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryState {
    /// Nothing: it has every migration, or none because it is new.
    Current,
    /// Migrations it does not have yet, or a checksum to bring up to date.
    Outdated,
    /// Its first migration ran from an earlier text with other tables, so it
    /// has to be copied into a new database ([`super::older_library`]).
    OlderSchema,
}

/// Reads what opening the library takes, without changing it.
pub async fn library_state(db: &Database) -> Result<LibraryState> {
    let applied = applied_migrations(db).await?;
    if is_up_to_date(&applied, &embedded_migrator()) {
        return Ok(LibraryState::Current);
    }
    Ok(match applied.as_slice() {
        [] => LibraryState::Current,
        [only] if older_library::is_older_schema(only.version, &only.checksum) => {
            LibraryState::OlderSchema
        }
        _ => LibraryState::Outdated,
    })
}

/// A migration the library records.
#[derive(sqlx::FromRow)]
struct AppliedMigration {
    version: i64,
    checksum: Vec<u8>,
    success: bool,
}

/// Every migration the library records, read without changing it.
async fn applied_migrations(db: &Database) -> Result<Vec<AppliedMigration>> {
    let mut read = db.begin_read().await?;
    let rows = if !has_migrations_table(&mut read).await? {
        Vec::new()
    } else {
        sqlx::query_as("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *read)
            .await
            .map_err(PersistenceError::from)?
    };
    read.commit().await?;
    Ok(rows)
}

/// Why this build refuses a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A newer build has changed it.
    MadeByANewerBuild,
    /// It is from before the first migration this build has.
    TooOld,
}

/// Why migrations this build does not have stop it from opening the library,
/// if that is what stops it.
pub async fn refusal(db: &Database) -> Result<Option<Refusal>> {
    let (Some(first), Some(last)) = (
        earlier_migrations().iter().map(|m| m.version).min(),
        latest_embedded_migration_version(),
    ) else {
        return Ok(None);
    };
    let applied = applied_migrations(db).await?;
    if applied.iter().any(|row| row.version > last) {
        return Ok(Some(Refusal::MadeByANewerBuild));
    }
    Ok(applied
        .iter()
        .any(|row| row.version < first)
        .then_some(Refusal::TooOld))
}

/// Creates the tables of the first earlier migration, and nothing later.
pub(super) async fn create_first_schema(tx: &mut WriteTx) -> Result<()> {
    let earlier = earlier_migrations();
    let first = Migrator {
        migrations: Cow::Owned(
            earlier
                .iter()
                .filter(|migration| migration.version == older_library::FIRST_MIGRATION)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    };
    apply(tx, &first).await
}

#[cfg(test)]
mod tests;
