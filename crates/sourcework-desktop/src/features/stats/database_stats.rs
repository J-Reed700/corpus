use async_trait::async_trait;
use sourcework_core::application::ports::DatabaseStatsPort;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::Database;

pub struct DatabaseStatsAdapter {
    database: Database,
}

impl DatabaseStatsAdapter {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[async_trait]
impl DatabaseStatsPort for DatabaseStatsAdapter {
    async fn get_database_size_bytes(&self) -> Result<i64> {
        super::repository::database_size_bytes(&self.database).await
    }
}
