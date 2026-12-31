//! SQLite integration tests for `sourcework_core::shared::persistence::sql_like`.

use super::sql_like::directory_prefix_pattern;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::Row;

/// The behaviour that matters is what SQLite actually matches, so assert
/// against a real database rather than on the pattern string alone.
#[tokio::test]
async fn sqlite_matches_only_the_intended_subtree() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("open in-memory db");

    sqlx::query("CREATE TABLE docs (file_path TEXT NOT NULL)")
        .execute(&pool)
        .await
        .expect("create table");

    let sep = std::path::MAIN_SEPARATOR;
    let paths = [
        format!("/data/notes{}a.md", sep),           // inside — match
        format!("/data/notes{}sub{}b.md", sep, sep), // nested — match
        format!("/data/notes-archive{}c.md", sep),   // sibling — must NOT match
        format!("/data/notes.bak{}d.md", sep),       // sibling — must NOT match
        "/data/notes".to_string(),                   // the dir row itself — excluded
        format!("/data/other{}e.md", sep),           // unrelated — must NOT match
    ];
    for p in &paths {
        sqlx::query("INSERT INTO docs (file_path) VALUES (?)")
            .bind(p)
            .execute(&pool)
            .await
            .expect("insert");
    }

    let rows = sqlx::query(
        r"SELECT file_path FROM docs WHERE file_path LIKE ? ESCAPE '\' ORDER BY file_path",
    )
    .bind(directory_prefix_pattern("/data/notes"))
    .fetch_all(&pool)
    .await
    .expect("select");

    let matched: Vec<String> = rows.iter().map(|r| r.get::<String, _>(0)).collect();
    assert_eq!(
        matched,
        vec![
            format!("/data/notes{}a.md", sep),
            format!("/data/notes{}sub{}b.md", sep, sep),
        ],
        "only paths strictly inside /data/notes should match"
    );
}

/// A directory whose name contains `_` must not match arbitrary characters
/// in that position.
#[tokio::test]
async fn sqlite_treats_underscore_literally() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("open in-memory db");

    sqlx::query("CREATE TABLE docs (file_path TEXT NOT NULL)")
        .execute(&pool)
        .await
        .expect("create table");

    let sep = std::path::MAIN_SEPARATOR;
    for p in [
        format!("/data/my_notes{}a.md", sep),
        format!("/data/myXnotes{}b.md", sep),
    ] {
        sqlx::query("INSERT INTO docs (file_path) VALUES (?)")
            .bind(&p)
            .execute(&pool)
            .await
            .expect("insert");
    }

    let count: i64 =
        sqlx::query_scalar(r"SELECT COUNT(*) FROM docs WHERE file_path LIKE ? ESCAPE '\'")
            .bind(directory_prefix_pattern("/data/my_notes"))
            .fetch_one(&pool)
            .await
            .expect("count");

    assert_eq!(count, 1, "`_` must not act as a single-character wildcard");
}
