use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::Database;

pub async fn initialize_database(db: &Database) -> Result<()> {
    tracing::info!("Initializing database...");

    let migrated =
        crate::infrastructure::persistence::database::migrate::run_migrations_reporting(db).await?;
    if migrated {
        if let Err(error) = db.wal_checkpoint_truncate().await {
            tracing::debug!(%error, "Post-migration WAL checkpoint skipped");
        }
    }

    Ok(())
}
