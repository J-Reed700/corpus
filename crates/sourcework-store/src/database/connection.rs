use sourcework_core::shared::error::{AppError, Result, ResultExt};
use sourcework_core::shared::fs::held_files::rename_closed_file;
use sourcework_runtime::persistence::{db_err, Database};
pub use sourcework_runtime::persistence::{open_to_change, open_to_read};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a statement waits for a lock held outside the write queue: another program on the
/// file, the rollback of a unit dropped mid-run, the optimize a connection runs when it opens.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a unit waits for a connection, which units hold only while they run.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// Readers run side by side in WAL mode and each connection keeps its own page cache, so this
/// bounds memory (4 readers × 8 MiB + 1 writer × 16 MiB = 48 MiB ceiling, down from 180 MiB).
const READER_MAX_CONNECTIONS: u32 = 4;

/// Writers serialize through a dedicated single-connection pool so reading spikes
/// never starve write transactions.
const WRITER_MAX_CONNECTIONS: u32 = 1;

/// One connection stays open so the first unit after a quiet spell does not pay for opening it.
const MIN_CONNECTIONS: u32 = 1;

/// An idle connection closes and gives back its cache quickly after burst reads.
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/// A connection is replaced so the optimize at open runs again in a long session.
const MAX_LIFETIME: Duration = Duration::from_secs(1800);

/// Physical WAL file size ceiling (64 MiB): SQLite truncates the `-wal` file
/// after checkpoints once it exceeds this bound instead of letting bulk
/// indexing or migrations leave a multi-hundred-MiB WAL on disk indefinitely.
const JOURNAL_SIZE_LIMIT_BYTES: &str = "67108864";

/// Per-reader SQLite page cache budget (8 MiB, negative = KiB).
const READER_CACHE_SIZE_KIB: &str = "-8000";

/// Writer SQLite page cache budget (16 MiB, negative = KiB).
const WRITER_CACHE_SIZE_KIB: &str = "-16000";

/// The rows ANALYZE reads per index when optimize refreshes statistics, SQLite's recommended
/// bound, which keeps it short on a large library.
const ANALYSIS_LIMIT: u32 = 400;

/// Prepared-statement LRU capacity per SQLite connection. Raised from SQLx's
/// default of 100 because Sourcework's schema spans ~190 tables across
/// documents, search, chat, memory, learning, review, and hub workflows;
/// keeping 512 statements warm avoids repeated SQLite bytecode recompilation.
const STATEMENT_CACHE_CAPACITY: usize = 512;

/// Auxiliary SQLite worker threads allowed per connection for large sorts and
/// index builds (`PRAGMA threads`), bounded to match the reader pool's
/// concurrency budget.
const SQLITE_WORKER_THREADS: &str = "4";

pub struct DatabaseConnection {
    database: Database,
    /// Where a corrupt database was moved before a fresh one was created, when
    /// that happened on this open. The user otherwise sees only an empty
    /// library; this is what lets the app say why.
    recovered_from: Option<PathBuf>,
}

/// Tracing target of the corruption-recovery event, stable so the log viewer
/// and support can find it.
pub const DB_RECOVERY_TARGET: &str = "sourcework::db_recovery";

/// Whether SQLite's message says the file itself is damaged.
pub fn reports_corruption(message: &str) -> bool {
    message.contains("corrupt")
        || message.contains("database disk image is malformed")
        || message.contains("SQLITE_CORRUPT")
        || message.contains("file is not a database")
}

/// Rename `db_path` to `backup_path`, moving its `-wal`, `-shm`, and `-journal`
/// sidecars FIRST (and rolling back any already-moved files on error).
///
/// Moving sidecars before `db_path` guarantees that a locked `-wal` (e.g. a
/// Windows lock timeout or mid-recovery crash) can never leave `db_path`
/// absent next to an orphaned corrupt WAL that SQLite would replay into a
/// freshly created database on the next launch.
pub async fn move_database(db_path: &Path, backup_path: &Path) -> std::io::Result<()> {
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        let from = sidecar_path(db_path, suffix);
        let to = sidecar_path(backup_path, suffix);
        match rename_closed_file(from.clone(), to.clone()).await {
            Ok(()) => moved.push((from, to)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                rollback_renamed_files(&moved).await;
                return Err(e);
            }
        }
    }
    if let Err(e) = rename_closed_file(db_path.to_path_buf(), backup_path.to_path_buf()).await {
        rollback_renamed_files(&moved).await;
        return Err(e);
    }
    Ok(())
}

async fn rollback_renamed_files(moved: &[(PathBuf, PathBuf)]) {
    for (original, backup) in moved.iter().rev() {
        if let Err(err) = rename_closed_file(backup.clone(), original.clone()).await {
            tracing::warn!(
                from = %backup.display(),
                to = %original.display(),
                error = %err,
                "Failed to roll back moved database sidecar after recovery failure"
            );
        }
    }
}

/// `sourcework.db` + `-wal` → `sourcework.db-wal`, SQLite's own naming.
fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut name = db_path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

impl DatabaseConnection {
    pub async fn new(db_path: PathBuf) -> Result<Self> {
        // Connect with corruption detection and automatic recovery.
        let (reader_pool, writer_pool, recovered_from) =
            Self::create_pools_with_corruption_recovery(&db_path).await?;
        let database = Database::with_writer_pool(reader_pool, writer_pool);
        Self::assert_foreign_keys_enabled(&database).await?;

        Ok(Self {
            database,
            recovered_from,
        })
    }

    async fn assert_foreign_keys_enabled(database: &Database) -> Result<()> {
        let mut read = database
            .begin_read()
            .await
            .context("Failed to check foreign key status")?;
        let fk_enabled: (i32,) = sqlx::query_as("PRAGMA foreign_keys")
            .fetch_one(&mut *read)
            .await
            .map_err(db_err)
            .context("Failed to check foreign key status")?;
        read.commit()
            .await
            .context("Failed to check foreign key status")?;

        if fk_enabled.0 != 1 {
            return Err(AppError::Database(
                "Failed to enable foreign key constraints".to_string(),
            ));
        }
        Ok(())
    }

    /// Opens an existing SQLite database without creating it, without running
    /// corruption move-aside recovery, and without executing migrations.
    /// Used by live CLI admin commands so they never race schema migrations
    /// against a running `sourcework-hub serve` or desktop instance.
    pub async fn open_existing_no_migrate(db_path: PathBuf) -> Result<Self> {
        if !db_path.is_file() {
            return Err(AppError::NotFound(format!(
                "Database file not found at {}. Start `sourcework-hub serve` or Sourcework once first.",
                db_path.display()
            )));
        }
        let connect_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(false)
            .busy_timeout(BUSY_TIMEOUT)
            .statement_cache_capacity(STATEMENT_CACHE_CAPACITY)
            .pragma("foreign_keys", "ON")
            .pragma("journal_mode", "WAL")
            .pragma("synchronous", "NORMAL")
            .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)
            .pragma("temp_store", "MEMORY")
            .pragma("mmap_size", "268435456")
            .pragma("threads", SQLITE_WORKER_THREADS)
            .analysis_limit(ANALYSIS_LIMIT)
            .optimize_on_close(false, None);

        let (reader_pool, writer_pool) =
            Self::open_pools_once(&connect_options).await.map_err(|e| {
                AppError::Database(format!(
                    "Failed to open existing database at {}: {e}",
                    db_path.display()
                ))
            })?;
        let database = Database::with_writer_pool(reader_pool, writer_pool);
        Self::assert_foreign_keys_enabled(&database).await?;
        Ok(Self {
            database,
            recovered_from: None,
        })
    }

    /// The corrupt database moved aside on this open, if any.
    pub fn recovered_from(&self) -> Option<&Path> {
        self.recovered_from.as_deref()
    }

    /// Create SQLite pool with automatic corruption recovery
    ///
    /// Recovery Strategy:
    /// 1. Attempt to connect to database
    /// 2. If connection fails due to corruption:
    ///    - Rename sourcework.db to sourcework.db.corrupted-{timestamp}.bak
    ///    - Retry connection (creates fresh DB via create_if_missing)
    /// 3. If corruption detected during pragma check:
    ///    - Same recovery procedure
    ///
    /// This prevents the "hundreds of errors" scenario where a corrupted
    /// database causes infinite boot loops.
    async fn create_pools_with_corruption_recovery(
        db_path: &PathBuf,
    ) -> Result<(SqlitePool, SqlitePool, Option<PathBuf>)> {
        let connect_options = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .busy_timeout(BUSY_TIMEOUT)
            .statement_cache_capacity(STATEMENT_CACHE_CAPACITY)
            .pragma("foreign_keys", "ON") // Enable foreign keys
            .pragma("journal_mode", "WAL") // Write-ahead logging for better concurrency
            .pragma("synchronous", "NORMAL") // Balance between safety and speed
            .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES) // Cap retained WAL size at 64 MiB
            .pragma("temp_store", "MEMORY") // Use memory for temp tables
            .pragma("mmap_size", "268435456") // 256MB mapped database cache
            .pragma("threads", SQLITE_WORKER_THREADS) // Auxiliary sorter worker threads
            .analysis_limit(ANALYSIS_LIMIT)
            .optimize_on_close(false, None);

        match Self::open_pools_once(&connect_options).await {
            Ok((reader_pool, writer_pool)) => Ok((reader_pool, writer_pool, None)),
            Err(e) => {
                let error_msg = e.to_string();

                if reports_corruption(&error_msg) && db_path.exists() {
                    tracing::error!("Database corruption detected: {}", error_msg);
                    tracing::warn!("Attempting automatic recovery...");

                    let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
                    let backup_path =
                        db_path.with_extension(format!("corrupted-{}.bak", timestamp));

                    // Move corrupted database to backup
                    match move_database(db_path, &backup_path).await {
                        Ok(()) => {
                            tracing::warn!(
                                target: DB_RECOVERY_TARGET,
                                moved_to = %backup_path.display(),
                                error = %error_msg,
                                "Corrupt database moved aside; starting with an empty one"
                            );
                            tracing::info!("Creating fresh database at: {}", db_path.display());

                            let (fresh_reader, fresh_writer) =
                                Self::open_pools_once(&connect_options)
                                    .await
                                    .map_err(db_err)
                                    .context(
                                        "Failed to create fresh database after corruption recovery",
                                    )?;
                            Ok((fresh_reader, fresh_writer, Some(backup_path)))
                        }
                        Err(rename_err) => {
                            tracing::error!("Failed to move corrupted database: {}", rename_err);
                            Err(AppError::Database(format!(
                                "Database is corrupted and its files could not be moved aside. \
                                 Close other applications using {} and retry. \
                                 Recovery error: {}. \
                                 Original error: {}",
                                db_path.display(),
                                rename_err,
                                error_msg
                            )))
                        }
                    }
                } else {
                    // Not a corruption error, propagate original error
                    Err(AppError::Database(error_msg))
                }
            }
        }
    }

    async fn open_pools_once(
        connect_options: &SqliteConnectOptions,
    ) -> std::result::Result<(SqlitePool, SqlitePool), sqlx::Error> {
        // Open the single-connection writer pool first so `journal_mode = WAL`
        // is established without racing concurrent reader connections. Only the
        // writer runs `PRAGMA optimize` on open/close; reader connections have
        // `query_only = ON`, where `PRAGMA optimize` fails with SQLITE_READONLY
        // and would abort `SqliteConnection::close()` before worker shutdown.
        let writer_options = connect_options
            .clone()
            .pragma("auto_vacuum", "INCREMENTAL")
            .pragma("cache_size", WRITER_CACHE_SIZE_KIB)
            .pragma("optimize", "0x10002")
            .optimize_on_close(true, Some(ANALYSIS_LIMIT));
        let writer_pool = writer_pool_options()
            .connect_with(writer_options)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let reader_options = connect_options
            .clone()
            .pragma("cache_size", READER_CACHE_SIZE_KIB)
            .pragma("query_only", "ON")
            .optimize_on_close(false, None);
        let reader_pool = reader_pool_options().connect_lazy_with(reader_options);
        if let Err(error) = reader_pool.acquire().await {
            reader_pool.close().await;
            writer_pool.close().await;
            return Err(error);
        }
        Ok((reader_pool, writer_pool))
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    pub async fn close(self) -> Result<()> {
        self.database.close().await;
        Ok(())
    }
}

fn reader_pool_options() -> SqlitePoolOptions {
    SqlitePoolOptions::new()
        .max_connections(READER_MAX_CONNECTIONS)
        .min_connections(MIN_CONNECTIONS)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .idle_timeout(IDLE_TIMEOUT)
        .max_lifetime(MAX_LIFETIME)
}

fn writer_pool_options() -> SqlitePoolOptions {
    SqlitePoolOptions::new()
        .max_connections(WRITER_MAX_CONNECTIONS)
        .min_connections(MIN_CONNECTIONS)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .idle_timeout(IDLE_TIMEOUT)
        .max_lifetime(MAX_LIFETIME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn file_backed_pool_applies_connection_pragmas_and_closes_with_a_clone() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("settings.db");
        let connection = DatabaseConnection::new(db).await.unwrap();
        let database = connection.database().clone();

        // Holding two connections at once verifies these settings are applied
        // to every SQLite connection, rather than one arbitrary pooled handle.
        let mut first = database.begin_read().await.unwrap();
        let mut second = database.begin_read().await.unwrap();
        for conn in [&mut *first, &mut *second] {
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(
                sqlx::query_scalar::<_, String>("PRAGMA journal_mode")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap()
                    .to_lowercase(),
                "wal"
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA synchronous")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA cache_size")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                -8_000
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA journal_size_limit")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                67_108_864
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA temp_store")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                2
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA mmap_size")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                268_435_456
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA query_only")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                1
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("PRAGMA threads")
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap(),
                4
            );
        }
        drop((first, second));

        let mut writer = database.begin_write().await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA threads")
                .fetch_one(&mut *writer)
                .await
                .unwrap(),
            4
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA query_only")
                .fetch_one(&mut *writer)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA cache_size")
                .fetch_one(&mut *writer)
                .await
                .unwrap(),
            -16_000
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA journal_size_limit")
                .fetch_one(&mut *writer)
                .await
                .unwrap(),
            67_108_864
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA auto_vacuum")
                .fetch_one(&mut *writer)
                .await
                .unwrap(),
            2
        );
        writer.commit().await.unwrap();

        connection.close().await.unwrap();
        assert!(database.begin_read().await.is_err());
    }

    #[tokio::test]
    async fn each_connection_bounds_its_analysis() {
        let dir = tempfile::tempdir().unwrap();
        let connection = DatabaseConnection::new(dir.path().join("sourcework.db"))
            .await
            .unwrap();

        let mut read = connection.database().begin_read().await.unwrap();
        let limit: i64 = sqlx::query_scalar("PRAGMA analysis_limit")
            .fetch_one(&mut *read)
            .await
            .unwrap();
        drop(read);

        assert_eq!(limit, i64::from(ANALYSIS_LIMIT));
        assert_eq!(limit, 400);
        assert_eq!(STATEMENT_CACHE_CAPACITY, 512);
        connection.close().await.unwrap();
    }

    #[tokio::test]
    async fn a_stale_wal_and_shm_move_with_the_corrupt_database() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sourcework.db");
        let backup = dir.path().join("sourcework.corrupted-20260925_000000.bak");
        std::fs::write(&db, b"not a database").unwrap();
        std::fs::write(sidecar_path(&db, "-wal"), b"stale frames").unwrap();
        std::fs::write(sidecar_path(&db, "-shm"), b"stale index").unwrap();

        move_database(&db, &backup).await.unwrap();

        assert!(!db.exists());
        assert!(
            !sidecar_path(&db, "-wal").exists(),
            "stale WAL left beside the new DB"
        );
        assert!(!sidecar_path(&db, "-shm").exists());
        assert_eq!(std::fs::read(&backup).unwrap(), b"not a database");
        assert_eq!(
            std::fs::read(sidecar_path(&backup, "-wal")).unwrap(),
            b"stale frames"
        );
        assert_eq!(
            std::fs::read(sidecar_path(&backup, "-shm")).unwrap(),
            b"stale index"
        );
    }

    #[tokio::test]
    async fn a_database_without_a_wal_moves_alone() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sourcework.db");
        let backup = dir.path().join("sourcework.bak");
        std::fs::write(&db, b"x").unwrap();

        move_database(&db, &backup).await.unwrap();
        assert!(backup.exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_locked_wal_waits_for_close_without_moving_the_database_twice() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sourcework.db");
        let backup = dir.path().join("sourcework.bak");
        let wal = sidecar_path(&db, "-wal");
        std::fs::write(&db, b"corrupt database").unwrap();
        std::fs::write(&wal, b"stale frames").unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&wal)
            .unwrap();

        let mut moving = Box::pin(move_database(&db, &backup));
        assert!(futures::poll!(moving.as_mut()).is_pending());
        // Sidecars move BEFORE the main DB so a locked WAL never orphans itself
        // beside a missing DB file.
        assert!(db.exists());
        assert!(!backup.exists());
        drop(lock);
        moving.await.unwrap();

        assert_eq!(std::fs::read(&backup).unwrap(), b"corrupt database");
        assert_eq!(
            std::fs::read(sidecar_path(&backup, "-wal")).unwrap(),
            b"stale frames"
        );
        assert!(!wal.exists());
    }

    #[tokio::test]
    async fn rollback_journal_moves_and_sidecar_failure_rolls_back_without_orphaning_wal() {
        // 1. `-journal` moves alongside `-wal` and `-shm`.
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sourcework.db");
        let backup = dir.path().join("sourcework.corrupted.bak");
        std::fs::write(&db, b"corrupt").unwrap();
        std::fs::write(sidecar_path(&db, "-journal"), b"rollback journal").unwrap();

        move_database(&db, &backup).await.unwrap();
        assert!(!db.exists());
        assert!(!sidecar_path(&db, "-journal").exists());
        assert_eq!(
            std::fs::read(sidecar_path(&backup, "-journal")).unwrap(),
            b"rollback journal"
        );

        // 2. If moving `-shm` fails (e.g. destination is a non-empty directory),
        //    already-moved `-wal` is rolled back and `db` stays untouched so no
        //    corrupt sidecar can ever be orphaned beside a fresh database.
        let dir2 = tempfile::tempdir().unwrap();
        let db2 = dir2.path().join("sourcework.db");
        let backup2 = dir2.path().join("sourcework.corrupted.bak");
        std::fs::write(&db2, b"corrupt-db").unwrap();
        std::fs::write(sidecar_path(&db2, "-wal"), b"corrupt-wal").unwrap();
        std::fs::write(sidecar_path(&db2, "-shm"), b"corrupt-shm").unwrap();
        let blocking_dir = sidecar_path(&backup2, "-shm");
        std::fs::create_dir_all(&blocking_dir).unwrap();
        std::fs::write(blocking_dir.join("blocker"), b"x").unwrap();

        assert!(move_database(&db2, &backup2).await.is_err());
        assert!(
            db2.exists(),
            "db_path must remain in place when sidecar rename fails"
        );
        assert!(
            !backup2.exists(),
            "backup_path must not be created when sidecar rename fails"
        );
        assert_eq!(
            std::fs::read(sidecar_path(&db2, "-wal")).unwrap(),
            b"corrupt-wal",
            "already-moved -wal must be rolled back on subsequent sidecar failure"
        );
        assert!(!sidecar_path(&backup2, "-wal").exists());
    }

    #[tokio::test]
    async fn memory_attributes_are_found_by_scope_through_an_index() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();

        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN SELECT item_id FROM conversation_memory_attributes WHERE scope_kind = 'space' AND scope_key = ?",
        )
        .bind("space-1")
        .fetch_all(&pool)
        .await
        .unwrap();
        let detail: Vec<&str> = plan.iter().map(|row| row.3.as_str()).collect();
        assert!(
            detail
                .iter()
                .any(|d| d.contains("idx_memory_attributes_scope")),
            "{detail:?}"
        );
    }

    #[tokio::test]
    async fn opening_a_corrupt_file_records_where_it_was_moved() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sourcework.db");
        std::fs::write(&db, vec![0x42u8; 8192]).unwrap();
        std::fs::write(sidecar_path(&db, "-wal"), b"stale frames").unwrap();

        let connection = DatabaseConnection::new(db.clone()).await.unwrap();

        let moved = connection
            .recovered_from()
            .expect("recovery recorded")
            .to_path_buf();
        assert!(moved.exists());
        // The move of `-wal`/`-shm` alongside is covered above; SQLite may
        // already have discarded a WAL it could not read when the failed open
        // closed. What matters here is that nothing was replayed into the
        // fresh file.
        let mut read = connection.database().begin_read().await.unwrap();
        let fresh: (i32,) = sqlx::query_as("PRAGMA schema_version")
            .fetch_one(&mut *read)
            .await
            .unwrap();
        drop(read);
        assert_eq!(
            fresh.0, 0,
            "the database at the original path is a new, empty one"
        );
        connection.close().await.unwrap();
    }

    #[tokio::test]
    async fn populated_database_closes_readers_and_releases_file_for_rename() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("populated.db");
        let connection = DatabaseConnection::new(db.clone()).await.unwrap();

        let mut tx = connection.database().begin_write().await.unwrap();
        sqlx::query(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, label TEXT NOT NULL); \
             CREATE INDEX idx_items_label ON items(label);",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        for i in 0..32 {
            sqlx::query("INSERT INTO items (id, label) VALUES (?, ?)")
                .bind(i)
                .bind(format!("item-{i}"))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        // Exercise indexed reads across reader connections so SQLite records
        // planner-stat candidates that `PRAGMA optimize` on close would try to
        // write into `sqlite_stat1` if readers erroneously enabled optimize_on_close.
        let mut r1 = connection.database().begin_read().await.unwrap();
        let mut r2 = connection.database().begin_read().await.unwrap();
        let c1: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items WHERE label = 'item-1'")
            .fetch_one(&mut *r1)
            .await
            .unwrap();
        let c2: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items WHERE label = 'item-2'")
            .fetch_one(&mut *r2)
            .await
            .unwrap();
        assert_eq!((c1, c2), (1, 1));
        r1.commit().await.unwrap();
        r2.commit().await.unwrap();

        connection.close().await.unwrap();

        let moved = dir.path().join("populated-moved.db");
        rename_closed_file(db.clone(), moved.clone()).await.unwrap();
        assert!(moved.exists());
    }

    #[tokio::test]
    async fn helper_openers_apply_busy_timeout_and_existing_open_verifies_foreign_keys() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("pragmas.db");
        let conn = DatabaseConnection::new(db.clone()).await.unwrap();
        conn.close().await.unwrap();

        let existing = DatabaseConnection::open_existing_no_migrate(db.clone())
            .await
            .unwrap();
        let mut read = existing.database().begin_read().await.unwrap();
        let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&mut *read)
            .await
            .unwrap();
        assert_eq!(fk, 1);
        read.commit().await.unwrap();
        existing.close().await.unwrap();

        let expected_ms = i64::try_from(BUSY_TIMEOUT.as_millis()).unwrap();
        // Open with `open_to_change` first so the test database transitions
        // from WAL to rollback journal mode before `open_to_read` opens it
        // read-only with `journal_mode = DELETE`.
        let rw = open_to_change(&db).await.unwrap();
        let mut w = rw.begin_read().await.unwrap();
        let rw_busy: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&mut *w)
            .await
            .unwrap();
        assert_eq!(rw_busy, expected_ms);
        w.commit().await.unwrap();
        rw.close().await;

        let ro = open_to_read(&db).await.unwrap();
        let mut r = ro.begin_read().await.unwrap();
        let ro_busy: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&mut *r)
            .await
            .unwrap();
        assert_eq!(ro_busy, expected_ms);
        r.commit().await.unwrap();
        ro.close().await;
    }

    #[test]
    fn uuidv7_ids_are_version_7_and_time_ordered() {
        let first = uuid::Uuid::now_v7();
        std::thread::sleep(Duration::from_millis(2));
        let second = uuid::Uuid::now_v7();
        assert_eq!(first.get_version_num(), 7);
        assert_eq!(second.get_version_num(), 7);
        assert!(
            first.to_string() < second.to_string(),
            "UUIDv7 string representation must preserve chronological ordering: {first} vs {second}"
        );
    }
}
