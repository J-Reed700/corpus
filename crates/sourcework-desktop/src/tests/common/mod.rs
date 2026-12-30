//! The app's container for tests: the real one, on a migrated database in a
//! folder of its own and without an embedding model.

use crate::infrastructure::persistence::database::DatabaseConnection;
use crate::interfaces::di::Container;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::testing::sqlite::write_migrated;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

pub use sourcework_core::shared::testing::query_counts;

/// A container together with the folder it keeps its data in, which is deleted
/// once the test is done with it.
pub struct TestContainer {
    container: Container,
    _data_dir: TempDir,
}

impl Deref for TestContainer {
    type Target = Container;

    fn deref(&self) -> &Container {
        &self.container
    }
}

/// The app's own connection to a new database at the current schema in `path`.
pub async fn migrated_database(path: PathBuf) -> Result<DatabaseConnection> {
    write_migrated(&path).await?;
    DatabaseConnection::new(path).await
}

pub async fn setup_test_container() -> Result<TestContainer> {
    let data_dir = tempfile::tempdir()?;
    let connection = migrated_database(data_dir.path().join("test.db")).await?;
    let container = Container::new(
        connection.database().clone(),
        None,
        data_dir.path().to_path_buf(),
        Arc::default(),
    )
    .await?;
    Ok(TestContainer {
        container,
        _data_dir: data_dir,
    })
}
