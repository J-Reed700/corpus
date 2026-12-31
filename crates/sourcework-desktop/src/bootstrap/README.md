# Bootstrap (composition root)

Startup and shutdown for the Tauri app. `crates/sourcework-desktop/src/main.rs` calls into this
module; everything else about the app is built by the DI container it creates.

Startup wiring names every feature it starts, so it is the composition root,
not infrastructure. It is also a leaf: only the crate entry points (`main.rs`,
`lib.rs`, `bin/*`) may reference `crate::bootstrap`. The architecture ratchet
enforces this as `composition-root-import`
(`scripts/rust-architecture-check`).

## Module structure

```
bootstrap/
├── mod.rs                       # Re-exports + show_error_dialog
├── app.rs                       # initialize_app: the startup sequence
├── downloads.rs                 # Starts the download listeners and the queue
├── startup_reconciliation.rs    # Startup sweeps of what the last run left unfinished
├── startup_reconciliation/
│   ├── schedule.rs              # Which sweeps run, in what order, and what each logs
│   ├── attachments.rs           # Attachments of deleted conversations
│   ├── download_sessions.rs     # Stale downloads, orphaned sessions
│   ├── library_sweeps.rs        # Who owns the library files (the sweep gate), and the sweeps of what no row claims
│   ├── model_files.rs           # Model directories with no model record, abandoned part files
│   ├── repository.rs            # The rows the turn sweeps change
│   └── turns.rs                 # Stuck turns, interrupted verifications
├── idle_maintenance.rs          # The daily clean-up
├── instance_lock.rs             # One process per library
├── headless_hub.rs              # The Hub jobs, shared with `bin/sourcework-hub`
├── async_runtime.rs             # The Tokio runtime Tauri runs on
├── background_workers.rs        # Owns worker handles so shutdown can wait on them
└── shutdown.rs                  # graceful_shutdown
```

Setup steps with no feature imports stay in `infrastructure/setup/`, and this
module calls them:

```
infrastructure/setup/
├── directories.rs               # setup_app_directories, setup_model_directory
├── database.rs                  # setup_database: open sourcework.db + run migrations
├── observability.rs             # setup_tracing (see infrastructure/observability)
├── indexing_config.rs           # indexing config file shape
├── renderer_shutdown.rs         # Lets the renderer finish writes before quit
├── renderer_shutdown_macos.rs   # Routes AppKit Quit through the same save gate
└── tests.rs
```

## Startup order (`main.rs`)

1. `tauri_plugin_single_instance`: a second launch focuses the running window
   instead of starting another backend.
2. `infrastructure::setup::setup_tracing()`: stdout + daily log file,
   optional OpenTelemetry export.
3. `infrastructure::setup::renderer_shutdown::install(app)`.
4. `initialize_app(app)` (`app.rs`), which blocks on `initialize_app_async`:
   - `claim_directories`: creates the Tauri app data dir
     (`~/Library/Application Support/tech.sourcework.desktop/` on macOS), takes the
     lock that keeps a second process off the library, and creates
     `<app_data>/models`;
   - `open_container`: opens `<app_data>/sourcework.db` (WAL, foreign keys on,
     corrupt files moved aside), applies every pending sqlx migration from
     `crates/sourcework-desktop/migrations/`, builds the DI `Container`, and widens
     file access to the user's folders;
   - `start_backups`: deletes working copies a crash left, starts the scheduler;
   - `settle_before_workers`: the sweeps nothing may race, awaited;
   - `start_in_background`: every other sweep;
   - `downloads::start`: the download listeners and the queue;
   - the Hub jobs and the idle maintenance;
   - hands the container to Tauri, then starts what looks it up there: the
     embedding model, the in-app Hub and the document summaries.
5. `sourcework::plugins::init_plugins()` registers the feature plugins.

If initialization fails, the error is logged, shown with `show_error_dialog`
(blocking), `graceful_shutdown` runs, and the process exits with status 1.
Tauri would otherwise turn a setup-hook `Err` into an abort inside a macOS
callback.

## Shutdown

`graceful_shutdown(app_handle)` runs on exit and on failed startup. It closes
background task admission and cancels workers, then in order:

1. stops every `llama-server` sidecar and waits for it to exit
   (`SidecarRegistry::kill_all_and_wait`), while tasks, jobs and workers finish;
2. flushes the search indexes. The vector index flush has no time limit of its
   own, because one cut off part way leaves no manifest and the next launch
   rebuilds the index; only the limit on everything before the database close
   holds it;
3. closes the database, in a window of its own that the earlier phases cannot
   use up;
4. flushes tracing.

The time limits are the constants at the top of `shutdown.rs`.

Before any of that, `renderer_shutdown::defer` holds a window close or quit
until the renderer has finished its pending repository writes:

- The renderer acknowledges the request first, and only then saves. The one
  deadline is on that acknowledgement: a renderer that never answers is hung or
  gone, and the app exits without it. Once it has answered, saving takes as long
  as it takes.
- When the renderer could not save, or the request could not be sent to a window
  that is open, the app stays open.
- `renderer_shutdown_macos.rs` routes AppKit's Quit menu and Dock Quit through
  the same gate.

## Error messages

Setup functions return `String` errors written for end users: what failed and
where, what to try, then the original error. The library's own
(`infrastructure/setup/database.rs`) say that the data is still there, and never
suggest deleting it.

## Testing

```bash
cd crates/sourcework-desktop
cargo test --lib bootstrap
cargo test --lib infrastructure::setup
```
