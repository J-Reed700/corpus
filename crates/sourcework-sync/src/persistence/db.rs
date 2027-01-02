use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Database(PgPool);

impl Database {
    pub async fn connect(database_url: &str, max_connections: u32) -> Result<Self, sqlx::Error> {
        PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect(database_url)
            .await
            .map(Self)
    }

    /// Creates a lazy pool handle without opening any network sockets until a
    /// query is executed. Useful for database-free HTTP router tests.
    pub fn connect_lazy(database_url: &str) -> Result<Self, sqlx::Error> {
        PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy(database_url)
            .map(Self)
    }

    pub async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        sqlx::migrate!("./migrations").run(&self.0).await
    }

    pub async fn ping(&self) -> Result<(), sqlx::Error> {
        let _: i64 = sqlx::query_scalar("SELECT 1::bigint")
            .fetch_one(&self.0)
            .await?;
        Ok(())
    }

    /// A separate pool of one connection to the same database, for work that
    /// keeps its connection and would take it from the requests otherwise.
    pub(crate) fn dedicated_connection_pool(&self) -> PgPool {
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_lazy_with((*self.0.connect_options()).clone())
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    pub(crate) fn sqlx_pool(&self) -> &PgPool {
        &self.0
    }
}

impl From<PgPool> for Database {
    fn from(pool: PgPool) -> Self {
        Self(pool)
    }
}
