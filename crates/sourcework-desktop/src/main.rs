#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Import from the library crate
use sourcework::bootstrap;
use sourcework::infrastructure::setup;
use sourcework_core::shared::fs::roots::APP_ID;

#[cfg(feature = "desktop-e2e")]
mod desktop_e2e;

// IPC commands are exposed through domain-specific Tauri plugins.

fn run_app() -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;
    let mut context = tauri::generate_context!();
    // A test bundle has an id of its own, and no folders from another time.
    let folders = if context.config().identifier == APP_ID {
        tauri::async_runtime::block_on(bootstrap::former_names::move_id_folders())
    } else {
        Ok(())
    };
    if folders.is_err() {
        // A window would make the web view's storage anew where it is to go.
        context.config_mut().app.windows.clear();
    }
    let mut builder =
        tauri::Builder::default().on_page_load(setup::renderer_watchdog::on_page_load);
    #[cfg(target_os = "macos")]
    {
        builder = builder.on_web_content_process_terminate(
            setup::renderer_watchdog::on_web_content_process_terminate,
        );
    }
    #[cfg(feature = "desktop-e2e")]
    {
        builder = builder.plugin(tauri_plugin_wdio_webdriver::init());
    }
    // Before the other plugins, so a second launch hands over to the running app
    // before any of its own setup runs: that setup would reap the first
    // instance's llama-server mid-turn and sweep and migrate the same database.
    // Only claim the single-instance lock when startup will proceed; a launch
    // parked on the "Lattice is still running" dialog has no main window and
    // must not swallow a fresh launch after the user quits Lattice.
    if folders.is_ok() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }
    builder
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(setup::window_material::plugin())
        // Frozen web snapshots: served only to the main webview, hash-checked
        // on every request, under a CSP that allows no script or network.
        .register_asynchronous_uri_scheme_protocol(
            sourcework::features::web::snapshots::protocol::SCHEME,
            |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                let label = ctx.webview_label().to_string();
                // raw-spawn: the scheme handler is called off the Tokio context; the response is sent when the task ends
                tauri::async_runtime::spawn(async move {
                    let response =
                        sourcework::features::web::snapshots::protocol::handle(app, label, request)
                            .await;
                    responder.respond(response);
                });
            },
        )
        // Pictures shown inline in chat answers: served only to the main
        // webview, hash-checked on every request, with the sniffed type.
        .register_asynchronous_uri_scheme_protocol(
            sourcework::features::web::images::protocol::SCHEME,
            |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                let label = ctx.webview_label().to_string();
                // raw-spawn: the scheme handler is called off the Tokio context; the response is sent when the task ends
                tauri::async_runtime::spawn(async move {
                    let response =
                        sourcework::features::web::images::protocol::handle(app, label, request)
                            .await;
                    responder.respond(response);
                });
            },
        )
        .setup(|app| {
            // Tracing requires the Tokio runtime available inside this hook.
            setup::setup_tracing();
            if let Err(error) = folders {
                bootstrap::refuse_to_start(app.handle(), error);
            }

            // Register before the webview can announce readiness. On macOS
            // this also routes AppKit's Cmd-Q/Dock Quit through the save gate.
            setup::renderer_shutdown::install(app.handle())?;
            setup::renderer_watchdog::install(app.handle());

            // Register the sidecar registry before anything can spawn a
            // sidecar. `sidecar_runtime_from_app` looks this up via
            // `app.try_state::<Arc<SidecarRegistry>>()` when starting a
            // llama-server child process. Registering first guarantees
            // every spawned sidecar is included in the shutdown sweep.
            app.manage(std::sync::Arc::new(
                sourcework::features::llm::engine::sidecar_manager::SidecarRegistry::new(),
            ));

            // Register the Memory Hub host controller before `initialize_app`
            // runs so startup uplink registration and auto-start can look it
            // up via `app.try_state::<HubHostController>()` before the `hub`
            // plugin initializes.
            app.manage(sourcework::features::hub::runtime_host::HubHostController::new());

            #[cfg(any(windows, target_os = "linux"))]
            setup::microphone::allow_in_main_window(app);

            setup::window_material::apply_to_main_window(app);

            // Plugins require the managed container. A failed initialization
            // shows its dialog and exits the process from inside this call;
            // an `Err` returned from this hook would abort the app instead.
            bootstrap::initialize_app(app);

            // The container is available to each domain plugin.
            for plugin in sourcework::plugins::init_plugins() {
                app.handle().plugin(plugin)?;
            }

            setup::renderer_watchdog::start(app.handle());

            Ok(())
        })
        .build(context)?
        .run(|app_handle, event| {
            match &event {
                // Cmd-Q on macOS, system-shutdown on Windows/Linux,
                // or anything that explicitly asks Tauri to exit.
                tauri::RunEvent::ExitRequested { api, .. } => {
                    if setup::renderer_shutdown::defer(app_handle) {
                        api.prevent_exit();
                    } else {
                        bootstrap::graceful_shutdown(app_handle);
                        setup::renderer_shutdown::finish_native_termination(app_handle);
                    }
                }
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::CloseRequested { api, .. },
                    ..
                } if label == "main" && setup::renderer_shutdown::defer(app_handle) => {
                    api.prevent_close();
                }
                // Clicking the red close button on macOS does not fire
                // `ExitRequested`
                // by default — Tauri keeps the app alive in the
                // dock. Our users expect "close window = quit"
                // (Sourcework is not a menu-bar app). When the last
                // window is destroyed, walk through the same
                // shutdown sequence and request Tauri exit.
                #[cfg(target_os = "macos")]
                tauri::RunEvent::WindowEvent {
                    event: tauri::WindowEvent::Destroyed,
                    ..
                } => {
                    use tauri::Manager;
                    let user_windows_left = app_handle.webview_windows().keys().any(|label| {
                        !sourcework::features::web::services::browser_reader::is_reader_window(
                            label,
                        )
                    });
                    if !user_windows_left {
                        tracing::info!("Last window destroyed on macOS; triggering app shutdown");
                        setup::renderer_shutdown::mark_unready(app_handle);
                        bootstrap::graceful_shutdown(app_handle);
                        setup::renderer_shutdown::finish_native_termination(app_handle);
                        app_handle.exit(0);
                    }
                }
                _ => {}
            }
        });

    Ok(())
}

fn main() {
    // A learner's lab code runs in a child copy of this executable. It serves
    // that one run and exits before any app state, window or plugin exists.
    if sourcework::features::learning::lab_runner::is_runner_invocation() {
        std::process::exit(sourcework::features::learning::lab_runner::run_child());
    }
    // The app, and only the app, keeps its files in the user's ~/.sourcework;
    // a test or an eval gets a scratch home unless it sets SOURCEWORK_HOME.
    sourcework_core::shared::fs::roots::use_the_users_home();
    // SAFETY: both set environment variables, which is only sound here while
    // this is still the process's one thread (before any runtime or helper
    // thread spawns).
    #[allow(unsafe_code)]
    unsafe {
        sourcework::features::transcription::engine::prefer_float_weights();
        sourcework::features::transcription::engine::limit_candle_threads();
    }
    sourcework::infrastructure::crash::install_panic_hook();
    // This entrypoint exists only in an instrumented, isolated test package.
    // Exercise the installed executable's signing policy and bundled assets
    // without adding a production IPC command or requiring a model response.
    #[cfg(feature = "desktop-e2e")]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--learning-runtime-self-test")) {
            let Some(resources) = args.next() else {
                eprintln!("A bundled Python resource directory is required.");
                std::process::exit(2);
            };
            if let Err(error) = desktop_e2e::learning_runtime_self_test::run(resources.into()) {
                eprintln!("Embedded runtime self-test failed: {error}");
                std::process::exit(1);
            }
            return;
        }
    }
    // Note: setup_tracing() moved to .setup() hook where Tokio runtime is available for OTEL

    let runtime = bootstrap::async_runtime::install().unwrap_or_else(|e| {
        eprintln!("Fatal error: Failed to start the async runtime: {}", e);
        std::process::exit(1);
    });
    if let Err(e) = run_app() {
        eprintln!("Fatal error: Failed to run application: {}", e);
        std::process::exit(1);
    }
    // Dropping a runtime waits for its blocking tasks; the app exits without waiting.
    runtime.shutdown_background();
}
