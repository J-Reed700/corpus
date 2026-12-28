//! The database. The only way to a connection is a unit of work, and every
//! unit that writes waits its turn.
use std::future::Future;
use std::panic::Location;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;

use super::error::PersistenceError;
use super::transactions::{disable_query_only, is_query_only, ReadTx, WriteTx};
use super::write_turns::WriteTurns;

/// One database file. Clones share its write queue.
#[derive(Clone, Debug)]
pub struct Database {
    reader_pool: SqlitePool,
    writer_pool: Option<SqlitePool>,
    turns: Arc<WriteTurns>,
}

impl Database {
    /// The database over a single pool (for tests / in-memory pools where
    /// separate pools would not share `:memory:`). Make one per file: a second
    /// `Database` on the same file would have a write queue of its own.
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            reader_pool: pool,
            writer_pool: None,
            turns: Arc::new(WriteTurns::new()),
        }
    }

    /// The database with a reader pool and a dedicated writer pool. Make one
    /// per file: a second `Database` on the same file would have a write queue
    /// of its own.
    pub fn with_writer_pool(reader_pool: SqlitePool, writer_pool: SqlitePool) -> Self {
        Self {
            reader_pool,
            writer_pool: Some(writer_pool),
            turns: Arc::new(WriteTurns::new()),
        }
    }

    fn writer(&self) -> &SqlitePool {
        self.writer_pool.as_ref().unwrap_or(&self.reader_pool)
    }

    /// Begins a unit of work that writes. It waits behind every unit that asked
    /// to write before it, holding no connection while it waits, then takes
    /// SQLite's write lock as it begins.
    #[track_caller]
    pub fn begin_write(
        &self,
    ) -> impl Future<Output = Result<WriteTx, PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let turn = self.turns.take(at).await?;
            WriteTx::start(self.writer(), turn).await
        }
    }

    /// Returns the urgent write handle for interactive user actions such as
    /// job cancellation and direct content edits.
    pub fn urgent(&self) -> UrgentWrites<'_> {
        UrgentWrites { database: self }
    }

    /// Begins a unit of work that only reads. Readers take no turn and never
    /// wait for writers.
    pub async fn begin_read(&self) -> Result<ReadTx, PersistenceError> {
        ReadTx::start(&self.reader_pool).await
    }

    /// Copies the whole database into a new file (`VACUUM INTO`). It only
    /// reads this database, so writers carry on meanwhile.
    pub async fn vacuum_into(&self, destination: &str) -> Result<(), PersistenceError> {
        let mut connection = self.reader_pool.acquire().await?;
        let mut conn = if is_query_only(&mut connection).await? {
            // Detach before disabling query_only so task cancellation mid-VACUUM
            // can never return a writable connection to the read-only pool.
            let mut detached = connection.detach();
            disable_query_only(&mut detached).await?;
            VacuumConn::Detached(detached)
        } else {
            VacuumConn::Pooled(connection)
        };
        let result = sqlx::query("VACUUM INTO ?")
            .bind(destination)
            .execute(conn.as_mut())
            .await;
        if let VacuumConn::Detached(detached) = conn {
            let _ = sqlx::Connection::close(detached).await;
        }
        result?;
        Ok(())
    }

    /// Rewrites the file without its free pages. SQLite refuses it inside a
    /// transaction, and it writes the whole file, so it waits its turn.
    #[track_caller]
    pub fn vacuum(&self) -> impl Future<Output = Result<(), PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let _turn = self.turns.take(at).await?;
            let mut connection = self.writer().acquire().await?;
            sqlx::query("VACUUM").execute(&mut *connection).await?;
            Ok(())
        }
    }

    /// Checkpoint the WAL and truncate the `-wal` file back to zero bytes when
    /// no concurrent reader pins old frames. Returns `(busy, log_frames, checkpointed_frames)`.
    #[track_caller]
    pub fn wal_checkpoint_truncate(
        &self,
    ) -> impl Future<Output = Result<(i64, i64, i64), PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let _turn = self.turns.take(at).await?;
            let mut connection = self.writer().acquire().await?;
            let row: (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
                .fetch_one(&mut *connection)
                .await?;
            Ok(row)
        }
    }

    /// Configure `auto_vacuum = INCREMENTAL` on the database header. On an
    /// existing non-empty database this takes effect on the next `VACUUM`.
    #[track_caller]
    pub fn set_auto_vacuum_incremental(
        &self,
    ) -> impl Future<Output = Result<(), PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let _turn = self.turns.take(at).await?;
            let mut connection = self.writer().acquire().await?;
            sqlx::query("PRAGMA auto_vacuum = INCREMENTAL")
                .execute(&mut *connection)
                .await?;
            Ok(())
        }
    }

    /// Reclaim up to 256 freelist pages (~1 MiB at 4 KiB page size) in one
    /// bounded incremental vacuum slice without locking out writers for long.
    #[track_caller]
    pub fn incremental_vacuum_slice(
        &self,
    ) -> impl Future<Output = Result<(), PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let _turn = self.turns.take(at).await?;
            let mut connection = self.writer().acquire().await?;
            sqlx::query("PRAGMA incremental_vacuum(256)")
                .execute(&mut *connection)
                .await?;
            Ok(())
        }
    }

    /// Read `(page_count, freelist_count, auto_vacuum_mode)` in a single
    /// read snapshot (`auto_vacuum`: 0 = NONE, 1 = FULL, 2 = INCREMENTAL).
    pub async fn storage_stats(&self) -> Result<(i64, i64, i64), PersistenceError> {
        let mut read = self.begin_read().await?;
        let page_count: i64 = sqlx::query_scalar("PRAGMA page_count")
            .fetch_one(&mut *read)
            .await?;
        let freelist_count: i64 = sqlx::query_scalar("PRAGMA freelist_count")
            .fetch_one(&mut *read)
            .await?;
        let auto_vacuum: i64 = sqlx::query_scalar("PRAGMA auto_vacuum")
            .fetch_one(&mut *read)
            .await?;
        read.commit().await?;
        Ok((page_count, freelist_count, auto_vacuum))
    }

    /// Ask the writer connection to release unused SQLite page-cache memory.
    #[track_caller]
    pub fn shrink_writer_memory(
        &self,
    ) -> impl Future<Output = Result<(), PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let _turn = self.turns.take(at).await?;
            let mut connection = self.writer().acquire().await?;
            sqlx::query("PRAGMA shrink_memory")
                .execute(&mut *connection)
                .await?;
            Ok(())
        }
    }

    /// Ask a pooled reader connection to release unused SQLite page-cache memory.
    pub async fn shrink_reader_memory(&self) -> Result<(), PersistenceError> {
        let mut read = self.begin_read().await?;
        sqlx::query("PRAGMA shrink_memory")
            .execute(&mut *read)
            .await?;
        read.commit().await?;
        Ok(())
    }

    /// Whether a connection can be had.
    pub async fn is_reachable(&self) -> bool {
        self.reader_pool.acquire().await.is_ok()
    }

    /// Ends every writer still waiting for its turn with `Closed`, then waits
    /// for the connections in use to come back and closes the pool(s).
    pub async fn close(&self) {
        self.turns.close();
        if let Some(writer_pool) = &self.writer_pool {
            tokio::join!(self.reader_pool.close(), writer_pool.close());
        } else {
            self.reader_pool.close().await;
        }
    }

    /// Connections the pool(s) hold open, for shutdown diagnostics.
    pub fn open_connections(&self) -> u32 {
        self.reader_pool.size() + self.writer_pool.as_ref().map_or(0, SqlitePool::size)
    }
}

/// Write unit opener for latency-sensitive user interactions.
pub struct UrgentWrites<'a> {
    database: &'a Database,
}

impl UrgentWrites<'_> {
    #[track_caller]
    pub fn begin_write(
        &self,
    ) -> impl Future<Output = Result<WriteTx, PersistenceError>> + Send + '_ {
        let at = Location::caller();
        async move {
            let turn = self.database.turns.take_urgent(at).await?;
            WriteTx::start(self.database.writer(), turn).await
        }
    }
}

enum VacuumConn {
    Pooled(sqlx::pool::PoolConnection<sqlx::Sqlite>),
    Detached(sqlx::SqliteConnection),
}

impl VacuumConn {
    fn as_mut(&mut self) -> &mut sqlx::SqliteConnection {
        match self {
            Self::Pooled(conn) => conn,
            Self::Detached(conn) => conn,
        }
    }
}

/// How long an auxiliary connection waits for a lock held outside the write queue.
const AUX_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Opens a database file other than the live one only to read it: read-only, with a rollback
/// journal so no -wal/-shm appears beside a file that may sit on read-only or synced storage.
pub async fn open_to_read(path: &Path) -> Result<Database, PersistenceError> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .busy_timeout(AUX_BUSY_TIMEOUT)
        .journal_mode(SqliteJournalMode::Delete)
        .foreign_keys(false);
    open_single_connection(options).await
}

/// Opens an existing database file other than the live one to change it (a snapshot copy, a
/// restore candidate): rollback journal, foreign keys off.
pub async fn open_to_change(path: &Path) -> Result<Database, PersistenceError> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .busy_timeout(AUX_BUSY_TIMEOUT)
        .journal_mode(SqliteJournalMode::Delete)
        .foreign_keys(false);
    open_single_connection(options).await
}

async fn open_single_connection(
    options: SqliteConnectOptions,
) -> Result<Database, PersistenceError> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    Ok(Database::new(pool))
}
