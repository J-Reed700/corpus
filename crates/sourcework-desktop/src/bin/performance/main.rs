//! How long the app takes, and how much memory, on a library of a known size.
//!
//! ```text
//! cargo run --release --features performance --bin performance -- build DIR [--documents N]
//! cargo run --release --features performance --bin performance -- measure DIR [--opens N] [--searches N] [--turns N]
//! ```
//!
//! `build` makes a library in `DIR` by importing made-up notes through the
//! app's own import, and reports what an import costs. `measure` opens that
//! library again and again, each time in a new process and as `build` left it,
//! and reports startup, search, chat and memory as the middle of those runs.
//! Both print one JSON object; what they are doing goes to stderr.
//!
//! What runs is the shipped code, at the app's default settings:
//! `setup_database`, `Container::new`, and the functions behind the Library's
//! import, the search page and a chat turn. Two things are left out: the window,
//! and the models, which `embedder.rs` and `chat.rs` stand in for.
//!
//! The app finds its files through the home folder, so each measured process
//! gets one inside `DIR`: a run never reads or writes the user's own library.

mod chat;
mod corpus;
mod embedder;
mod gauge;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use serde_json::{json, Map, Value};
use sourcework::features::indexing::commands::index_file_with_settings_impl;
use sourcework::features::model_management::commands_extra::set_active_embedding_model_impl;
use sourcework::features::search::commands::hybrid_search_impl;
use sourcework::features::settings::repository::SettingsRepository;
use sourcework::infrastructure::setup::database::setup_database;
use sourcework::interfaces::di::states::{IndexingFeatureState, ModelManagementState, SearchState};
use sourcework::Container;
use sourcework_core::application::contracts::settings::SettingsDto;
use sourcework_core::application::ports::SettingsRepositoryPort;
use sourcework_core::domain::models::downloaded::{DownloadedModel, ModelLocation};
use sourcework_core::shared::fs::roots::SOURCEWORK_HOME_ENV;
use sourcework_core::shared::ipc::ApiError;
use sourcework_core::shared::process::BoundCommand;

use gauge::{clock_ms, file_mib, processor_ms, spread, Memory, Report, Stopwatch, Took};

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const USAGE: &str = "usage: performance build DIR [--documents N]\n       \
                     performance measure DIR [--opens N] [--searches N] [--turns N]";
const MODEL: &str = "stand-in-embedding";
/// Set for the processes that are measured, to the stand-in's address.
const ENDPOINT_ENV: &str = "SOURCEWORK_PERFORMANCE_ENDPOINT";
/// Set for them too, to the folder they open as the app's data.
const APP_DATA_ENV: &str = "SOURCEWORK_PERFORMANCE_APP_DATA";

struct Args {
    command: String,
    dir: PathBuf,
    documents: usize,
    opens: usize,
    searches: usize,
    turns: usize,
}

fn parse_args() -> Res<Args> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let dir = PathBuf::from(args.next().ok_or(USAGE)?);
    let mut parsed = Args {
        command,
        dir,
        documents: 2_000,
        opens: 7,
        searches: 200,
        turns: 10,
    };
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?.parse::<usize>()?;
        match flag.as_str() {
            "--documents" => parsed.documents = value.max(1),
            "--opens" => parsed.opens = value.max(1),
            "--searches" => parsed.searches = value.max(1),
            "--turns" => parsed.turns = value.max(1),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(parsed)
}

fn main() -> Res<()> {
    let started = Stopwatch::start();
    let args = parse_args()?;
    if let Ok(endpoint) = std::env::var(ENDPOINT_ENV) {
        let app_data = PathBuf::from(std::env::var(APP_DATA_ENV)?);
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
            )
            .with_writer(std::io::stderr)
            .init();
        let runtime = sourcework::bootstrap::async_runtime::install()?;
        let report = runtime.block_on(async {
            match args.command.as_str() {
                "build" => import(&args, &app_data, endpoint).await,
                "measure" => open_and_search(&args, &app_data, endpoint, started).await,
                _ => Err(USAGE.into()),
            }
        })?;
        println!("{report}");
        return Ok(());
    }
    let runtime = tokio::runtime::Runtime::new()?;
    let report = runtime.block_on(async {
        let endpoint = embedder::serve().await?;
        match args.command.as_str() {
            "build" => build(&args, &endpoint).await,
            "measure" => measure(&args, &endpoint).await,
            _ => Err(USAGE.into()),
        }
    })?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

async fn build(args: &Args, endpoint: &str) -> Res<Value> {
    if args.dir.exists() {
        return Err(format!("{} exists; build makes a new library", args.dir.display()).into());
    }
    std::fs::create_dir_all(args.dir.join("home"))?;
    std::fs::create_dir_all(built(&args.dir))?;
    std::fs::create_dir_all(notes(&args.dir))?;
    std::fs::write(model_path(&args.dir), embedder::model_file())?;
    for position in 0..args.documents {
        std::fs::write(note_path(&args.dir, position), corpus::note(position))?;
    }
    eprintln!("importing {} notes", args.documents);
    run_measured(args, &built(&args.dir), endpoint).await
}

async fn measure(args: &Args, endpoint: &str) -> Res<Value> {
    let built = built(&args.dir);
    if !built.join("sourcework.db").is_file() {
        return Err(format!("{} holds no library; run build first", args.dir.display()).into());
    }
    let mut runs = Vec::new();
    for open in 1..=args.opens {
        eprintln!("open {open} of {}", args.opens);
        // A run saves settings and a conversation. In a copy they are gone
        // before the next one, which would otherwise open a different library.
        let copy = tempfile::Builder::new()
            .prefix("open-")
            .tempdir_in(&args.dir)?;
        copy_folder(&built, copy.path())?;
        runs.push(run_measured(args, copy.path(), endpoint).await?);
        copy.close()?;
    }
    let mut report = Map::new();
    let names = runs.first().and_then(Value::as_object);
    for name in names.into_iter().flat_map(Map::keys) {
        let values = runs
            .iter()
            .filter_map(|run| run.get(name).and_then(Value::as_f64))
            .collect();
        report.insert(name.clone(), spread(values));
    }
    Ok(json!({
        "opens": args.opens,
        "searches_per_open": args.searches,
        "turns_per_open": args.turns,
        "measured": report,
    }))
}

/// Copies what is in `from` to `to` and waits until it is on the disk, so the
/// copying is over when a run starts.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            let mut copy = std::fs::File::create(&target)?;
            std::io::copy(&mut std::fs::File::open(entry.path())?, &mut copy)?;
            copy.sync_all()?;
        }
    }
    Ok(())
}

/// This program again, in a new process that sees only the made-up library,
/// with `app_data` as the app's data.
async fn run_measured(args: &Args, app_data: &Path, endpoint: &str) -> Res<Value> {
    let home = args.dir.canonicalize()?.join("home");
    let output = BoundCommand::new(std::env::current_exe()?)
        .arg(&args.command)
        .arg(args.dir.canonicalize()?)
        .args(["--documents", &args.documents.to_string()])
        .args(["--searches", &args.searches.to_string()])
        .args(["--turns", &args.turns.to_string()])
        .env(ENDPOINT_ENV, endpoint)
        .env(APP_DATA_ENV, app_data.canonicalize()?)
        .env("HOME", &home)
        // Windows finds the home folder without `HOME`.
        .env(SOURCEWORK_HOME_ENV, home.join(".sourcework"))
        // How the app knows a test run: keys stay in memory, and the
        // user's keychain is neither read nor asked about.
        .env("RUST_TEST_THREADS", "1")
        .env_remove("SOURCEWORK_USE_OS_KEYRING")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .await?
        .wait_with_output()
        .await?;
    if !output.status.success() {
        return Err(format!("the measured process failed: {}", output.status).into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// Refuses to go on when the app would look for its files anywhere but in
/// `dir`.
fn require_own_home(dir: &Path) -> Res<()> {
    let root = sourcework_core::shared::fs::roots::web_archive_root()?;
    if root.starts_with(dir) {
        return Ok(());
    }
    Err(format!(
        "the app would use {}, outside {}",
        root.display(),
        dir.display()
    )
    .into())
}

async fn open(args: &Args, app_data: &Path, endpoint: &str) -> Res<(Container, Took, Took)> {
    require_own_home(&args.dir)?;
    let watch = Stopwatch::start();
    let connection = setup_database(app_data.join("sourcework.db")).await?;
    let database_took = watch.read();
    let watch = Stopwatch::start();
    let container = Container::new(
        connection.database().clone(),
        None,
        app_data.to_path_buf(),
        Arc::default(),
    )
    .await?
    .with_embedding_starter(Arc::new(embedder::StandIn {
        endpoint: endpoint.to_owned(),
    }));
    container.refresh_allowed_roots().await?;
    Ok((container, database_took, watch.read()))
}

/// Stops background work, saves the index and closes the database, as quitting
/// the app does, so the next open finds a library that was closed properly.
async fn close(container: &Container) -> Res<()> {
    container.jobs().close();
    container.core.background().close();
    container.jobs().drain().await;
    container.core.background().wait().await;
    if let Some(index) = container.search.index_persistence() {
        index.flush_if_dirty().await?;
    }
    container.database().close().await;
    Ok(())
}

async fn import(args: &Args, app_data: &Path, endpoint: String) -> Res<Value> {
    let mut settings = SettingsDto::default();
    // The app only reads folders the user chose. Watching stays off: each
    // import below is timed on its own.
    settings.indexing.indexed_paths = vec![notes(&args.dir).to_string_lossy().into_owned()];
    settings.indexing.auto_index_new_files = false;
    SettingsRepository::new(app_data.to_path_buf())
        .await?
        .save_all(&settings)
        .await?;
    let (container, ..) = open(args, app_data, &endpoint).await?;
    let model = DownloadedModel::new(
        uuid::Uuid::new_v4().to_string(),
        MODEL.to_owned(),
        MODEL.to_owned(),
        ModelLocation::LocalFile {
            path: model_path(&args.dir),
        },
        i64::try_from(std::fs::metadata(model_path(&args.dir))?.len())?,
        "qwen3".to_owned(),
        None,
    )?;
    container.downloaded_models().save(&model).await?;
    let model_state = ModelManagementState::from_container(&container);
    set_active_embedding_model_impl(&model_state, MODEL).await?;
    container.get_or_load_embedding().await?;

    let indexing_state = IndexingFeatureState::from_container(&container);
    let mut took = Vec::new();
    let mut passages = 0;
    let watch = Stopwatch::start();
    for position in 0..args.documents {
        let one = Stopwatch::start();
        let path = note_path(&args.dir, position);
        let response = index_file_with_settings_impl(
            &indexing_state,
            path.to_string_lossy().into_owned(),
            None,
        )
        .await
        .into_result()
        .map_err(refused)?;
        took.push(one.read());
        passages += response.chunks_created;
        if (position + 1) % 200 == 0 {
            eprintln!("imported {} of {}", position + 1, args.documents);
        }
    }
    let total = watch.read();
    let memory = Memory::read()?;
    let one = Stopwatch::start();
    close(&container).await?;
    let closing = one.read();
    let mut report = Report::default();
    report.value("documents", args.documents as f64);
    report.value("passages", passages as f64);
    report.value("import_seconds", total.seconds());
    report.spread("import_one_ms", clock_ms(&took));
    report.spread("import_one_processor_ms", processor_ms(&took));
    report.value("close_seconds", closing.seconds());
    report.memory("after_import", &memory);
    report.value("database_mib", file_mib(&app_data.join("sourcework.db"))?);
    Ok(report.finish())
}

async fn open_and_search(
    args: &Args,
    app_data: &Path,
    endpoint: String,
    started: Stopwatch,
) -> Res<Value> {
    let (container, database, core) = open(args, app_data, &endpoint).await?;
    let usable = started.read();
    let memory_usable = Memory::read()?;
    container.search.wait_for_vector_index().await?;
    let search_ready = started.read();
    let memory_ready = Memory::read()?;

    let search_state = SearchState::from_container(&container);
    let results = SettingsDto::default().search.max_results as usize;
    let first = Stopwatch::start();
    let found = hybrid_search_impl(
        &search_state,
        corpus::query(0),
        results,
        "hybrid".to_owned(),
    )
    .await
    .into_result()
    .map_err(refused)?;
    let first = first.read();
    if found.is_empty() {
        return Err("the first search found nothing, so searches measure nothing".into());
    }

    let mut report = Report::default();
    report.took("open_database", &database);
    report.took("build_app", &core);
    report.took("usable", &usable);
    report.took("search_ready", &search_ready);
    report.took("first_search", &first);

    // Each kind of search gets queries no other one has used, so none is
    // answered from what another left in a cache.
    let mut next_query = 1;
    let embedding = container.get_or_load_embedding().await?;
    let mut took = Vec::new();
    for _ in 0..args.searches {
        let query = corpus::query(next_query);
        next_query += 1;
        let one = Stopwatch::start();
        embedding.embed_query(&query).await?;
        took.push(one.read());
    }
    report.repeated("stand_in_embedding", &took);
    for (name, mode) in [
        ("keyword_search", "keyword"),
        ("meaning_search", "semantic"),
        ("search", "hybrid"),
    ] {
        let mut took = Vec::new();
        for _ in 0..args.searches {
            let query = corpus::query(next_query);
            next_query += 1;
            let one = Stopwatch::start();
            hybrid_search_impl(&search_state, query, results, mode.to_owned())
                .await
                .into_result()
                .map_err(refused)?;
            took.push(one.read());
        }
        report.repeated(name, &took);
    }
    report.memory("usable", &memory_usable);
    report.memory("search_ready", &memory_ready);
    report.memory("after_searches", &Memory::read()?);
    chat::choose_model(container.settings_repository().as_ref(), &endpoint).await?;
    let runtime = container.chat_runtime();
    chat::measure(runtime.as_ref(), &endpoint, args.turns, &mut report).await?;
    report.memory("after_chat", &Memory::read()?);
    let one = Stopwatch::start();
    close(&container).await?;
    report.took("close", &one.read());
    Ok(report.finish())
}

/// The app's data as `build` leaves it. `measure` only ever copies it. The rest
/// of `dir` is shared by every run: the library holds absolute paths into it.
fn built(dir: &Path) -> PathBuf {
    dir.join("app-data")
}

fn model_path(dir: &Path) -> PathBuf {
    dir.join("stand-in.gguf")
}

fn notes(dir: &Path) -> PathBuf {
    dir.join("notes")
}

fn note_path(dir: &Path, position: usize) -> PathBuf {
    notes(dir).join(format!("note-{position:06}.md"))
}

/// What the app would have told the user.
fn refused(error: ApiError) -> String {
    format!("{:?}: {}", error.code, error.message)
}
