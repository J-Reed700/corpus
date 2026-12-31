//! SQLite integration tests for `sourcework_core::shared::testing::query_counts`.

use sourcework_core::shared::testing::query_counts::{count_reads, count_writes};
use tracing::Instrument;

#[tokio::test]
async fn counter_observes_worker_reads_and_excludes_writes() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let (_, count) = count_reads(async {
        sqlx::query("CREATE TABLE test (id INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        async {
            sqlx::query("SELECT 1").fetch_one(&pool).await.unwrap();
        }
        .instrument(tracing::info_span!("inner_reader"))
        .await;
        sqlx::query("SELECT 2").fetch_one(&pool).await.unwrap();
    })
    .await;
    assert_eq!(count, 2);

    let (_, writes) = count_writes(async {
        sqlx::query("INSERT INTO test VALUES (1)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("SELECT id FROM test")
            .fetch_all(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE test SET id = 2")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM test")
            .execute(&pool)
            .await
            .unwrap();
    })
    .await;
    assert_eq!(writes, 3);
}

#[tokio::test]
async fn a_read_units_check_of_its_own_changes_is_not_counted() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let database = crate::persistence::Database::new(pool);
    let (_, count) = count_reads(async {
        let mut read = database.begin_read().await.unwrap();
        sqlx::query("SELECT 1").fetch_one(&mut *read).await.unwrap();
        read.commit().await.unwrap();
    })
    .await;
    assert_eq!(count, 1);
}
