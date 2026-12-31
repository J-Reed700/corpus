use std::path::Path;

use sha2::{Digest, Sha384};
use sourcework_runtime::persistence::earlier_migrations::earlier_migrations;
use sourcework_runtime::persistence::WriteTx;

use super::*;

const COPY: &str = "backups/before-first-update.db";

async fn change(path: &Path, sql: &'static str) {
    let conn = db::DatabaseConnection::new(path.to_path_buf())
        .await
        .unwrap();
    let mut tx: WriteTx = conn.database().begin_write().await.unwrap();
    sqlx::raw_sql(sql).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    conn.close().await.unwrap();
}

async fn start(path: &Path) {
    setup_database(path.to_path_buf())
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
}

/// A library as the last build with the earlier migrations left it.
async fn library_from_lattice(path: &Path) {
    let conn = open(path).await.unwrap();
    let mut tx = conn.database().begin_write().await.unwrap();
    earlier_migrations()
        .run_direct(None, &mut *tx, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    conn.close().await.unwrap();
}

#[tokio::test]
async fn a_library_is_copied_before_its_first_update_and_only_then() {
    let folder = tempfile::tempdir().unwrap();
    let new = folder.path().join("new/library.db");
    std::fs::create_dir(new.parent().unwrap()).unwrap();
    start(&new).await;
    start(&new).await;
    assert!(
        !new.with_file_name("backups").exists(),
        "nothing was updated"
    );

    let path = folder.path().join("library.db");
    let copy = folder.path().join(COPY);
    library_from_lattice(&path).await;
    change(
        &path,
        "CREATE TABLE marker (note TEXT); INSERT INTO marker VALUES ('before the update')",
    )
    .await;
    start(&path).await;
    let kept = db::open_to_read(&copy).await.unwrap();
    let mut read = kept.begin_read().await.unwrap();
    let note: String = sqlx::query_scalar("SELECT note FROM marker")
        .fetch_one(&mut *read)
        .await
        .unwrap();
    assert_eq!(note, "before the update");
    let migrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&mut *read)
        .await
        .unwrap();
    assert_eq!(migrations, 136);
    drop(read);
    kept.close().await;

    // The next update leaves that copy as it is.
    let before = std::fs::read(&copy).unwrap();
    let crlf = sqlx::migrate!("../sourcework-desktop/migrations")
        .iter()
        .next()
        .unwrap()
        .sql
        .as_str()
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    let conn = open(&path).await.unwrap();
    let mut tx = conn.database().begin_write().await.unwrap();
    sqlx::query("UPDATE _sqlx_migrations SET checksum = ?1")
        .bind(Sha384::digest(crlf.as_bytes()).to_vec())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        library_state(conn.database()).await.unwrap(),
        LibraryState::Outdated
    );
    conn.close().await.unwrap();
    start(&path).await;
    assert_eq!(std::fs::read(&copy).unwrap(), before);
}

#[tokio::test]
async fn a_library_this_build_cannot_open_is_left_alone_and_the_reader_is_told_where_it_is() {
    for (sql, reason) in [
        (
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (29990101000000, 'newer', 1, x'07', 0)",
            "newer version",
        ),
        (
            "UPDATE _sqlx_migrations SET version = 20260427000000",
            "before 16 September 2026",
        ),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        start(&path).await;
        change(&path, sql).await;

        let error = setup_database(path.clone())
            .await
            .err()
            .expect("refused")
            .to_string();

        assert!(error.contains(reason), "{error}");
        assert!(error.contains(path.to_str().unwrap()), "{error}");
        assert!(!folder.path().join("backups").exists());
    }
}

#[test]
fn no_message_tells_the_reader_to_delete_their_library() {
    let path = Path::new("/library/sourcework.db");
    let error = AppError::Database("database is locked".into());
    for message in [
        open_failure(path, &error),
        update_failure(path, &error),
        refused(path, Refusal::TooOld),
        refused(path, Refusal::MadeByANewerBuild),
    ] {
        assert!(message.contains("/library/sourcework.db"), "{message}");
        assert!(message.contains("Please don't delete"), "{message}");
        assert!(!message.contains("Delete"), "{message}");
    }
}
