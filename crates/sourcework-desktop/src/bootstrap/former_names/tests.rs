use super::*;
use sourcework_core::shared::persistence::Database;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

/// A user's home and data directory as Lattice left them.
struct Lattice {
    root: tempfile::TempDir,
}

impl Lattice {
    async fn new(vault_setting: Option<&str>) -> Self {
        let lattice = Self {
            root: tempfile::tempdir().unwrap(),
        };
        let home = lattice.home();
        for file in [
            ".lattice/files/ab/a.pdf",
            ".cache/lattice/models/m/m.gguf",
            "Lattice/notes/n.md",
            "data/.lattice-instance-id",
            "data/.lattice-hub-spoke.1.token",
            "data/.lattice.lock.pid",
        ] {
            write(&home.join(file), file);
        }
        if let Some(vault) = vault_setting {
            let model = lattice.at(".cache/lattice/models/m/m.gguf");
            write(
                &lattice.data().join("settings.json"),
                &serde_json::json!({
                    "version": 1,
                    "settings": { "vault": { "vaultPath": vault }, "model": model }
                })
                .to_string(),
            );
        }
        let database = lattice.data().join("lattice.db");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&database)
                    .create_if_missing(true)
                    .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
        sqlx::query("CREATE TABLE paths (path TEXT)")
            .execute(&pool)
            .await
            .unwrap();
        for file in [
            ".lattice/files/ab/a.pdf",
            ".cache/lattice/models/m/m.gguf",
            "Lattice/notes/n.md",
            "data/.lattice-hub-spoke.1.token",
        ] {
            sqlx::query("INSERT INTO paths VALUES (?)")
                .bind(lattice.at(file).to_str())
                .execute(&pool)
                .await
                .unwrap();
        }
        pool.close().await;
        lattice
    }

    fn home(&self) -> PathBuf {
        self.root.path().to_path_buf()
    }

    /// `path` in the home folder, with the separators the app saves on this
    /// system.
    fn at(&self, path: &str) -> PathBuf {
        self.home().join(path).components().collect()
    }

    fn data(&self) -> PathBuf {
        self.home().join("data")
    }

    fn folder(&self, from: &str, to: &str) -> FolderMove {
        FolderMove {
            from: self.at(from),
            to: self.at(to),
        }
    }

    async fn settle(&self) -> Result<()> {
        move_library(
            &self.data(),
            &self.data().join("lattice.db"),
            &self.data().join("sourcework.db"),
            vec![
                self.folder(".lattice", ".sourcework"),
                self.folder(".cache/lattice", ".cache/sourcework"),
            ],
            Some(self.folder("Lattice", "Sourcework")),
        )
        .await
    }

    /// Every path the library has saved, from the home folder.
    async fn saved_paths(&self) -> Vec<String> {
        let database: Database =
            sourcework_core::shared::persistence::open_to_read(&self.data().join("sourcework.db"))
                .await
                .unwrap();
        let mut tx = database.begin_read().await.unwrap();
        let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM paths ORDER BY rowid")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        paths
            .iter()
            .map(|path| {
                Path::new(path)
                    .strip_prefix(self.root.path())
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/")
            })
            .collect()
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.data().join("settings.json")).unwrap())
            .unwrap()
    }

    fn has(&self, path: &str) -> bool {
        self.home().join(path).exists()
    }
}

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

const MOVED: [&str; 4] = [
    ".sourcework/files/ab/a.pdf",
    ".cache/sourcework/models/m/m.gguf",
    "Sourcework/notes/n.md",
    "data/.sourcework-hub-spoke.1.token",
];

#[tokio::test]
async fn a_library_made_as_lattice_gets_todays_names() {
    let library = Lattice::new(Some("")).await;
    library.settle().await.unwrap();

    assert_eq!(library.saved_paths().await, MOVED);
    for path in MOVED {
        assert!(library.has(path), "{path}");
    }
    assert!(library.has("data/.sourcework-instance-id"));
    assert!(library.has("data/backups/before-sourcework-names.db"));
    let model = library.at(".cache/sourcework/models/m/m.gguf");
    assert_eq!(
        library.settings().pointer("/settings/model"),
        Some(&serde_json::json!(model))
    );
    for gone in [
        ".lattice",
        ".cache/lattice",
        "Lattice",
        "data/lattice.db",
        "data/lattice.db-wal",
        "data/.lattice.lock",
        "data/.lattice.lock.pid",
        "data/.lattice-instance-id",
    ] {
        assert!(!library.has(gone), "{gone}");
    }
}

/// Stopped before the rename of the database at the latest, all of it runs
/// again.
#[tokio::test]
async fn a_move_that_was_cut_short_is_finished() {
    let library = Lattice::new(Some("")).await;
    library.settle().await.unwrap();
    let copy = library.data().join("backups").join(SAFETY_COPY);
    let before = std::fs::read(&copy).unwrap();
    // As if it had stopped with the folders moved and no path updated.
    std::fs::copy(&copy, library.data().join("lattice.db")).unwrap();
    std::fs::remove_file(library.data().join("sourcework.db")).unwrap();

    library.settle().await.unwrap();

    assert_eq!(library.saved_paths().await, MOVED);
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        before,
        "the copy is the first one"
    );
}

#[tokio::test]
async fn a_folder_that_exists_already_takes_in_what_it_lacks() {
    let library = Lattice::new(Some("")).await;
    write(&library.home().join(".sourcework/files/cd/c.pdf"), "new");
    library.settle().await.unwrap();
    assert!(library.has(".sourcework/files/cd/c.pdf"));
    assert!(library.has(".sourcework/files/ab/a.pdf"));
    assert!(!library.has(".lattice"));
}

#[tokio::test]
async fn notes_stay_where_the_user_put_them() {
    let library = Lattice::new(Some("/elsewhere")).await;
    library.settle().await.unwrap();
    assert!(library.has("Lattice/notes/n.md"));
    assert_eq!(library.saved_paths().await[2], "Lattice/notes/n.md");
    assert_eq!(
        library.settings().pointer("/settings/vault/vaultPath"),
        Some(&serde_json::json!("/elsewhere"))
    );
}

#[tokio::test]
async fn notes_keep_their_folder_when_the_new_name_is_taken() {
    let library = Lattice::new(Some("")).await;
    write(&library.home().join("Sourcework/main.rs"), "theirs");
    library.settle().await.unwrap();
    assert!(library.has("Lattice/notes/n.md"));
    assert!(!library.has("Sourcework/notes"));
    assert_eq!(library.saved_paths().await[2], "Lattice/notes/n.md");
    assert_eq!(
        library.settings().pointer("/settings/vault/vaultPath"),
        Some(&serde_json::json!(library.home().join("Lattice")))
    );
}

#[tokio::test]
async fn a_folder_called_lattice_without_notes_is_not_the_apps() {
    let library = Lattice::new(None).await;
    std::fs::remove_dir_all(library.home().join("Lattice")).unwrap();
    write(&library.home().join("Lattice/Cargo.toml"), "theirs");
    library.settle().await.unwrap();
    assert!(library.has("Lattice/Cargo.toml"));
    assert!(!library.has("Sourcework"));
}

#[tokio::test]
async fn nothing_moves_while_lattice_is_running() {
    let library = Lattice::new(Some("")).await;
    let lock = std::fs::File::create(library.data().join(".lattice.lock")).unwrap();
    lock.try_lock().unwrap();
    let error = library.settle().await.unwrap_err();
    assert!(error.to_string().contains("Lattice is still running"));
    assert!(library.has(".lattice/files/ab/a.pdf"));
    assert!(library.has("data/lattice.db"));
}

#[tokio::test]
async fn a_new_library_has_nothing_to_move() {
    let data = tempfile::tempdir().unwrap();
    let database = settle(data.path()).await.unwrap();
    assert_eq!(database, data.path().join("sourcework.db"));
    assert_eq!(std::fs::read_dir(data.path()).unwrap().count(), 0);
}

/// Opening the library sets a damaged file aside and starts a new one, which
/// the move must not stand in the way of.
#[tokio::test]
async fn a_damaged_database_is_left_to_the_recovery() {
    let library = Lattice::new(Some("")).await;
    std::fs::write(library.data().join("lattice.db"), "not a database").unwrap();
    library.settle().await.unwrap();
    let kept = std::fs::read_to_string(library.data().join("sourcework.db")).unwrap();
    assert_eq!(kept, "not a database");
    assert!(library.has(".sourcework/files/ab/a.pdf"));
}

#[tokio::test]
async fn a_library_with_only_a_database_and_no_moved_folders_succeeds() {
    let data = tempfile::tempdir().unwrap();
    let former_db = data.path().join("lattice.db");
    let current_db = data.path().join("sourcework.db");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&former_db)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::query("CREATE TABLE notes (title TEXT); INSERT INTO notes VALUES ('hello');")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    move_library(data.path(), &former_db, &current_db, Vec::new(), None)
        .await
        .unwrap();

    assert!(!former_db.exists());
    assert!(current_db.exists());
}

#[tokio::test]
async fn notes_collision_creates_valid_settings_when_none_existed() {
    let library = Lattice::new(None).await;
    write(&library.home().join("Sourcework/main.rs"), "theirs");
    library.settle().await.unwrap();

    assert!(library.has("Lattice/notes/n.md"));
    assert!(!library.has("Sourcework/notes"));
    assert_eq!(
        library.settings().pointer("/settings/vault/vaultPath"),
        Some(&serde_json::json!(library.home().join("Lattice")))
    );
    // Must deserialize as a valid SettingsDto without being quarantined.
    let parsed: sourcework_core::application::contracts::settings::SettingsDto =
        serde_json::from_value(library.settings()["settings"].clone()).unwrap();
    assert_eq!(
        parsed.vault.vault_path.as_str(),
        library.home().join("Lattice").to_str().unwrap()
    );
}

#[tokio::test]
async fn rename_files_does_not_overwrite_an_existing_sourcework_file() {
    let library = Lattice::new(Some("")).await;
    write(&library.data().join(".sourcework-instance-id"), "keep-me");
    library.settle().await.unwrap();
    assert_eq!(
        std::fs::read_to_string(library.data().join(".sourcework-instance-id")).unwrap(),
        "keep-me"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn symlinked_former_folder_beside_existing_target_is_not_rewritten() {
    let library = Lattice::new(Some("")).await;
    let target = tempfile::tempdir().unwrap();
    write(&target.path().join("files/ab/a.pdf"), "external");
    std::fs::remove_dir_all(library.home().join(".lattice")).unwrap();
    std::os::unix::fs::symlink(target.path(), library.home().join(".lattice")).unwrap();
    write(
        &library.home().join(".sourcework/files/cd/c.pdf"),
        "existing",
    );

    library.settle().await.unwrap();

    // Symlink stayed put, so DB paths into `.lattice` must stay pointing at it.
    assert!(library.home().join(".lattice").symlink_metadata().is_ok());
    assert_eq!(library.saved_paths().await[0], ".lattice/files/ab/a.pdf");
}
