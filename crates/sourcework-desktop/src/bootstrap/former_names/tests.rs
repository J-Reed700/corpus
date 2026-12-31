use super::*;
use crate::infrastructure::persistence::database::older_library::tests::library_from_16_september;
use crate::infrastructure::setup::setup_database;
use sourcework_core::shared::persistence::earlier_migrations::earlier_migrations;
use sourcework_core::shared::persistence::Database;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::slice::from_ref;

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

    fn id_folder(&self) -> FolderMove {
        self.folder("tech.lattice.app", "data")
    }

    async fn settle(&self) -> Result<()> {
        settle_with(
            &self.data(),
            vec![
                self.folder(".lattice", ".sourcework"),
                self.folder(".cache/lattice", ".cache/sourcework"),
            ],
            vec![self.id_folder()],
            Some(self.folder("Lattice", "Sourcework")),
        )
        .await
        .map(drop)
    }

    /// Puts the data directory where Lattice had it, with that path saved.
    async fn at_its_former_id(&self) {
        let former = self.id_folder().from;
        for name in ["lattice.db", "sourcework.db"] {
            let database = self.data().join(name);
            if !database.exists() {
                continue;
            }
            let db = sourcework_core::shared::persistence::open_to_change(&database)
                .await
                .unwrap();
            let mut tx = db.begin_write().await.unwrap();
            sqlx::query("INSERT INTO paths VALUES (?)")
                .bind(former.join("models/x").to_str())
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            db.close().await;
        }
        std::fs::rename(self.data(), former).unwrap();
    }

    /// Every path the library has saved, from the home folder.
    async fn saved_paths(&self) -> Vec<String> {
        let database: Database = open_to_change(&self.data().join("sourcework.db"))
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

/// A library from before those this build can open.
async fn make_too_old(database: &Path) {
    let db = open_to_change(database).await.unwrap();
    let mut tx = db.begin_write().await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, checksum BLOB, success BOOLEAN);
         INSERT INTO _sqlx_migrations VALUES (20260427000000, x'07', 1)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    db.close().await;
}

/// The reader is told what is wrong and where the library is, and not to try
/// again, which would not help.
fn assert_refused(outcome: Result<()>, database: &Path) {
    let error = outcome.unwrap_err().to_string();
    assert!(error.contains("before 16 September 2026"), "{error}");
    assert!(error.contains(database.to_str().unwrap()), "{error}");
    assert!(!error.contains(UNFINISHED), "{error}");
}

/// Lattice can still open such a library, so all of it has to stay where
/// Lattice looks for it.
#[tokio::test]
async fn nothing_moves_when_this_build_cannot_open_the_library() {
    let library = Lattice::new(Some("")).await;
    let database = library.data().join("lattice.db");
    make_too_old(&database).await;

    assert_refused(library.settle().await, &database);

    for path in [
        ".lattice/files/ab/a.pdf",
        ".cache/lattice/models/m/m.gguf",
        "Lattice/notes/n.md",
        "data/lattice.db",
        "data/.lattice-instance-id",
    ] {
        assert!(library.has(path), "{path}");
    }
    assert!(!library.has("data/sourcework.db"));
    assert!(!library.has("data/backups"));
}

#[tokio::test]
async fn a_data_folder_stays_when_this_build_cannot_open_its_library() {
    for name in ["lattice.db", "sourcework.db"] {
        let library = Lattice::new(None).await;
        let folder = library.id_folder();
        library.at_its_former_id().await;
        let database = folder.from.join(name);
        if name != "lattice.db" {
            std::fs::rename(folder.from.join("lattice.db"), &database).unwrap();
        }
        make_too_old(&database).await;
        let web_storage = library.folder("WebKit/tech.lattice.app", "WebKit/new");
        write(&web_storage.from.join("storage.db"), "ui");

        let folders = [web_storage.clone(), folder.clone()];
        assert_refused(move_id_folders_in(&folders).await, &database);

        assert!(web_storage.from.exists() && !web_storage.to.exists());

        assert!(database.exists());
        assert!(!folder.from.join(RELOCATED_MARKER).exists());
        assert!(!folder.to.exists());
    }
}

/// The first start after Lattice moves the library and then updates it.
#[tokio::test]
async fn a_moved_library_is_updated_and_copied_only_once() {
    let library = Lattice::new(Some("")).await;
    let former = open_to_change(&library.data().join("lattice.db"))
        .await
        .unwrap();
    let mut tx = former.begin_write().await.unwrap();
    earlier_migrations()
        .run_direct(None, &mut *tx, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    former.close().await;

    library.settle().await.unwrap();
    open_and_close(&library).await;

    assert_eq!(library.saved_paths().await, MOVED);
    assert!(library.has("data/backups/before-sourcework-names.db"));
    assert!(!library.has("data/backups/before-first-update.db"));
}

async fn open_and_close(library: &Lattice) {
    setup_database(library.data().join("sourcework.db"))
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
}

#[tokio::test]
async fn a_library_from_16_september_is_moved_and_converted() {
    let library = Lattice::new(None).await;
    let folder = library.id_folder();
    std::fs::rename(library.data(), &folder.from).unwrap();
    let former = folder.from.join("lattice.db");
    std::fs::remove_file(&former).unwrap();
    library_from_16_september(&former).await;

    move_id_folders_in(from_ref(&folder)).await.unwrap();
    library.settle().await.unwrap();
    open_and_close(&library).await;

    let database = open_to_change(&library.data().join("sourcework.db"))
        .await
        .unwrap();
    let mut read = database.begin_read().await.unwrap();
    let messages: Vec<String> =
        sqlx::query_scalar("SELECT content FROM conversation_messages ORDER BY id")
            .fetch_all(&mut *read)
            .await
            .unwrap();
    assert_eq!(messages, ["Thanks", "About 75%", "How wet?"]);
    let document: String = sqlx::query_scalar("SELECT file_path FROM documents")
        .fetch_one(&mut *read)
        .await
        .unwrap();
    assert_eq!(document, "/notes/sourdough.md");
    assert!(!folder.from.exists());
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
async fn the_data_folder_moves_to_the_new_id_with_the_paths_into_it() {
    let library = Lattice::new(Some("")).await;
    library.at_its_former_id().await;
    move_id_folders_in(from_ref(&library.id_folder()))
        .await
        .unwrap();
    assert!(!library.has("tech.lattice.app"));
    library.settle().await.unwrap();

    let mut expected = MOVED.map(str::to_owned).to_vec();
    expected.push("data/models/x".to_owned());
    assert_eq!(library.saved_paths().await, expected);
    assert!(!library.has(&format!("data/{RELOCATED_MARKER}")));
}

#[tokio::test]
async fn a_library_with_todays_names_still_follows_its_data_folder() {
    let library = Lattice::new(Some("")).await;
    library.settle().await.unwrap();
    library.at_its_former_id().await;
    move_id_folders_in(from_ref(&library.id_folder()))
        .await
        .unwrap();
    library.settle().await.unwrap();
    assert_eq!(library.saved_paths().await.last().unwrap(), "data/models/x");
}

#[tokio::test]
async fn a_data_folder_in_use_does_not_move() {
    let library = Lattice::new(None).await;
    library.at_its_former_id().await;
    let folder = library.id_folder();
    for name in [FORMER_LOCK_FILE, LOCK_FILE] {
        let running = lock(&folder.from.join(name)).unwrap();
        assert!(
            move_id_folders_in(from_ref(&folder)).await.is_err(),
            "{name}"
        );
        assert!(folder.from.exists() && !folder.to.exists());
        drop(running);
    }
    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(folder.to.join(FORMER_DATABASE_FILE).exists());
}

#[tokio::test]
async fn a_new_data_folder_takes_the_library_in_only_if_it_has_none() {
    let library = Lattice::new(None).await;
    library.at_its_former_id().await;
    let folder = library.id_folder();
    write(&folder.to.join("crashes/one.json"), "new");
    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(folder.to.join(FORMER_DATABASE_FILE).exists());
    assert!(folder.to.join("crashes/one.json").exists());

    write(&folder.from.join(FORMER_DATABASE_FILE), "started afresh");
    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(folder.from.join(FORMER_DATABASE_FILE).exists());
}

#[test]
fn the_app_id_is_the_bundles() {
    let config: Value = serde_json::from_str(include_str!("../../../tauri.conf.json")).unwrap();
    assert_eq!(config["identifier"], roots::APP_ID);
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

    settle_with(data.path(), Vec::new(), Vec::new(), None)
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

/// Finder leaves its own file in both, for one.
#[tokio::test]
async fn paths_follow_the_files_when_one_stays_behind() {
    let library = Lattice::new(Some("")).await;
    write(&library.home().join(".lattice/.DS_Store"), "old");
    write(&library.home().join(".sourcework/.DS_Store"), "new");
    library.settle().await.unwrap();

    assert!(library.has(".lattice/.DS_Store"));
    assert!(library.has(MOVED[0]));
    assert_eq!(library.saved_paths().await, MOVED);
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

#[tokio::test]
async fn an_interrupted_merge_resumes_and_moves_remaining_files() {
    let library = Lattice::new(Some("")).await;
    library.at_its_former_id().await;
    let folder = library.id_folder();

    // Simulate a crash mid-merge after the database reached `folder.to` while
    // settings, WAL, relocation marker, and merging marker remained in `from`.
    std::fs::create_dir_all(&folder.to).unwrap();
    std::fs::rename(
        folder.from.join(FORMER_DATABASE_FILE),
        folder.to.join(FORMER_DATABASE_FILE),
    )
    .unwrap();
    write(&folder.from.join("lattice.db-wal"), "wal-bytes");
    write(&folder.from.join(RELOCATED_MARKER), "");
    write(&folder.from.join(MERGING_MARKER), "");

    move_id_folders_in(from_ref(&folder)).await.unwrap();

    assert!(!folder.from.exists());
    assert!(folder.to.join("settings.json").exists());
    assert!(folder.to.join("lattice.db-wal").exists());
    assert!(folder.to.join(RELOCATED_MARKER).exists());
    assert!(!folder.to.join(MERGING_MARKER).exists());
}

#[tokio::test]
async fn non_library_folder_moves_into_empty_target_but_skips_populated_target() {
    let root = tempfile::tempdir().unwrap();
    let folder = FolderMove {
        from: root.path().join("WebKit/tech.lattice.app"),
        to: root.path().join("WebKit/tech.sourcework.desktop"),
    };
    write(&folder.from.join("localstorage/state.db"), "old-ui");
    std::fs::create_dir_all(&folder.to).unwrap();

    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(!folder.from.exists());
    assert!(folder.to.join("localstorage/state.db").exists());

    // Now `folder.to` is populated; a fresh `folder.from` must not overwrite it.
    write(&folder.from.join("localstorage/other.db"), "stale");
    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(folder.from.join("localstorage/other.db").exists());
}

#[tokio::test]
async fn a_lock_in_the_data_folder_stops_sibling_folders_from_moving() {
    let library = Lattice::new(None).await;
    library.at_its_former_id().await;
    let data = library.id_folder();
    let webkit = FolderMove {
        from: library.home().join("WebKit/tech.lattice.app"),
        to: library.home().join("WebKit/tech.sourcework.desktop"),
    };
    write(&webkit.from.join("storage.db"), "ui");

    // Put webkit FIRST to verify the upfront lock check blocks it even when
    // ordered ahead of the data directory.
    let held = lock(&data.from.join(LOCK_FILE)).unwrap();
    let error = move_id_folders_in(&[webkit.clone(), data.clone()])
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Sourcework is already running"));
    assert!(webkit.from.exists() && !webkit.to.exists());
    drop(held);

    move_id_folders_in(&[webkit.clone(), data.clone()])
        .await
        .unwrap();
    assert!(!webkit.from.exists() && webkit.to.join("storage.db").exists());
    assert!(!data.from.exists() && data.to.join(FORMER_DATABASE_FILE).exists());
}

#[tokio::test]
async fn a_running_lattice_stops_nothing_when_nothing_is_to_move() {
    let library = Lattice::new(None).await;
    library.at_its_former_id().await;
    let folder = library.id_folder();
    write(&folder.to.join("sourcework.db"), "in use");
    let _running = lock(&folder.from.join(FORMER_LOCK_FILE)).unwrap();

    move_id_folders_in(from_ref(&folder)).await.unwrap();
    assert!(folder.from.join(FORMER_DATABASE_FILE).exists());
}
