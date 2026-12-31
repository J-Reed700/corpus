//! Per-crate dependency and import boundaries: the Memory Hub crates (design
//! doc `docs/design/2026-12-20-memory-hub.md` §3), `sourcework-core`,
//! `sourcework-sync`, and the engine crates (`sourcework-llm`, `sourcework-audio`,
//! `sourcework-backup`, `sourcework-explorer`, `sourcework-indexing`, `sourcework-store`,
//! `sourcework-chat`, `sourcework-review`, `sourcework-web`), which must build without
//! the desktop shell, unauthorized `tauri` crates, or heavy crates owned by
//! another adapter/engine (`candle-*`, `gix`).
//!
//! Each rule is enforced on both the crate's `Cargo.toml` (all dependency
//! tables, including `dev-dependencies`, `build-dependencies`, `target.*`,
//! and `package = "..."` renames) and every `.rs` file below its `src/`,
//! `tests/`, `examples/`, and `build.rs` (when present).
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};
use syn::{
    visit::{self, Visit},
    Attribute, UseTree,
};

use crate::ratchet::token_paths;

type Error = Box<dyn std::error::Error>;

/// Dependency and import limits for one workspace crate.
#[derive(Debug, Clone, Copy)]
struct CrateRule {
    /// Directory name under `crates/` (e.g. `sourcework-hub`).
    crate_name: &'static str,
    /// Exact Cargo package names forbidden in any dependency table.
    forbidden_packages: &'static [&'static str],
    /// Cargo package name prefixes forbidden in any dependency table.
    forbidden_package_prefixes: &'static [&'static str],
    /// Exact Cargo package names explicitly exempted from `forbidden_package_prefixes`.
    allowed_packages: &'static [&'static str],
    /// Exact Rust crate names (as written in paths) forbidden in source.
    forbidden_imports: &'static [&'static str],
    /// Rust crate name prefixes forbidden in source.
    forbidden_import_prefixes: &'static [&'static str],
    /// Exact Rust crate names explicitly exempted from `forbidden_import_prefixes`.
    allowed_imports: &'static [&'static str],
    /// Cargo package names that must NEVER appear in this crate's transitive
    /// dependency closure in the workspace `Cargo.lock`.
    forbidden_transitive_packages: &'static [&'static str],
    /// Human-readable rationale printed with each violation.
    reason: &'static str,
}

const RULES: &[CrateRule] = &[
    CrateRule {
        crate_name: "sourcework-hub",
        forbidden_packages: &[
            "tauri",
            "sqlx",
            "axum",
            "hyper",
            "reqwest",
            "rmcp",
            "sourcework",
            "gix",
            "imara-diff",
        ],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[],
        forbidden_imports: &[
            "tauri",
            "sqlx",
            "axum",
            "hyper",
            "reqwest",
            "rmcp",
            // `sourcework-desktop`'s library crate is named `sourcework`.
            "sourcework",
            "gix",
            "imara_diff",
        ],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "reqwest",
            "rustls",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-hub has zero sourcework-* dependencies (no I/O, Tauri, sqlx, HTTP, or MCP)",
    },
    CrateRule {
        crate_name: "sourcework-hub-server",
        forbidden_packages: &["tauri", "sourcework", "rquickjs", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-http",
            "sourcework-hub",
            "sourcework-mcp",
            "sourcework-runtime",
            "sourcework-store",
        ],
        forbidden_imports: &["tauri", "sourcework", "rquickjs", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_http",
            "sourcework_hub",
            "sourcework_mcp",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-hub-server is a Tauri-free hub engine and may only depend on sourcework-{core,http,hub,mcp,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, rquickjs, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-mcp",
        forbidden_packages: &["sourcework", "tauri", "sqlx", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-hub"],
        forbidden_imports: &["sourcework", "tauri", "sqlx", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_hub"],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "reqwest",
            "rustls",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
        ],
        reason: "sourcework-mcp is transport only and may only depend on sourcework-hub among sourcework-* crates (no sourcework-desktop, sourcework-core, tauri, or sqlx)",
    },
    CrateRule {
        crate_name: "sourcework-mcp-stdio",
        forbidden_packages: &["tauri", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[],
        forbidden_imports: &["sourcework", "tauri", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[],
        forbidden_transitive_packages: &["sqlx", "libsqlite3-sys", "tauri"],
        reason: "sourcework-mcp-stdio is a standalone bridge and may not depend on any sourcework-* or tauri* crate",
    },
    CrateRule {
        crate_name: "sourcework-core",
        forbidden_packages: &[
            "tauri",
            "sourcework",
            "gix",
            "imara-diff",
            "sqlx",
            "reqwest",
            "rustls",
            "rustls-native-certs",
            "axum",
            "notify-debouncer-full",
            "sysinfo",
            "objc2",
            "windows",
            "libc",
        ],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[],
        forbidden_imports: &[
            "tauri",
            "sourcework",
            "gix",
            "imara_diff",
            "sqlx",
            "reqwest",
            "rustls",
            "rustls_native_certs",
            "axum",
            "notify_debouncer_full",
            "sysinfo",
            "objc2",
            "windows",
            "libc",
        ],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "reqwest",
            "rustls",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-core is pure contracts/domain/shared utilities and may not depend on sqlx, reqwest, rustls, axum, notify-debouncer-full, sysinfo, objc2, windows, libc, any sourcework-* crate, tauri*, candle-*, or git adapter crates",
    },
    CrateRule {
        crate_name: "sourcework-runtime",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "axum", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core"],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "axum", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core"],
        forbidden_transitive_packages: &["reqwest", "tauri", "axum"],
        reason: "sourcework-runtime may only depend on sourcework-core among sourcework-* crates (no feature crates, sourcework-desktop, tauri*, reqwest, axum, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-http",
        forbidden_packages: &[
            "tauri",
            "sourcework",
            "sqlx",
            "axum",
            "gix",
            "imara-diff",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "libc",
        ],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core"],
        forbidden_imports: &[
            "tauri",
            "sourcework",
            "sqlx",
            "axum",
            "gix",
            "imara_diff",
            "sysinfo",
            "notify_debouncer_full",
            "objc2",
            "windows",
            "libc",
        ],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core"],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-http may only depend on sourcework-core among sourcework-* crates (no sqlx, sourcework-runtime, feature crates, sourcework-desktop, tauri*, axum, sysinfo, notify, or OS crates)",
    },
    CrateRule {
        crate_name: "sourcework-learning",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-index",
            "sourcework-runtime",
            "sourcework-store",
        ],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_index",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["reqwest", "tauri"],
        reason: "sourcework-learning may only depend on sourcework-{core,index,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, reqwest, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-index",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core", "sourcework-runtime"],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core", "sourcework_runtime"],
        forbidden_transitive_packages: &["reqwest", "tauri"],
        reason: "sourcework-index may only depend on sourcework-{core,runtime} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, reqwest, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-git",
        forbidden_packages: &["tauri", "sourcework", "sqlx", "reqwest"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core"],
        forbidden_imports: &["tauri", "sourcework", "sqlx", "reqwest"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core"],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "reqwest",
            "rustls",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-git may only depend on sourcework-core among sourcework-* crates (no sqlx, reqwest, sourcework-runtime, peer feature crates, sourcework-desktop, tauri*, or candle-* crates)",
    },
    CrateRule {
        crate_name: "sourcework-forge",
        forbidden_packages: &["tauri", "sourcework", "sqlx", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core", "sourcework-http"],
        forbidden_imports: &["tauri", "sourcework", "sqlx", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core", "sourcework_http"],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "sysinfo",
            "notify-debouncer-full",
            "objc2",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-forge may only depend on sourcework-{core,http} among sourcework-* crates (no sqlx, sourcework-runtime, peer feature crates, sourcework-desktop, tauri*, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-llm",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-http",
            "sourcework-index",
            "sourcework-runtime",
        ],
        // `sourcework-desktop`'s library crate is named `sourcework`.
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_http",
            "sourcework_index",
            "sourcework_runtime",
        ],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-llm may only depend on sourcework-{core,http,index,runtime} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-audio",
        // `sourcework` is `sourcework-desktop`'s library crate name.
        forbidden_packages: &["sourcework", "tauri", "sqlx", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-"],
        allowed_packages: &["sourcework-core"],
        forbidden_imports: &["sourcework", "tauri", "sqlx", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_"],
        allowed_imports: &["sourcework_core"],
        forbidden_transitive_packages: &[
            "sqlx",
            "libsqlite3-sys",
            "reqwest",
            "rustls",
            "sysinfo",
            "notify-debouncer-full",
            "windows",
            "tauri",
            "axum",
        ],
        reason: "sourcework-audio holds engines only and may only depend on sourcework-core among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri, sqlx, reqwest, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-indexing",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-http",
            "sourcework-runtime",
            "sourcework-store",
        ],
        // `sourcework-desktop`'s library crate is named `sourcework`.
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_http",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-indexing may only depend on sourcework-{core,http,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-store",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core", "sourcework-runtime"],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core", "sourcework_runtime"],
        forbidden_transitive_packages: &["reqwest", "tauri"],
        reason: "sourcework-store may only depend on sourcework-{core,runtime} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, reqwest, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-chat",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-http",
            "sourcework-index",
            "sourcework-runtime",
            "sourcework-store",
        ],
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_http",
            "sourcework_index",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-chat may only depend on sourcework-{core,http,index,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-review",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff", "reqwest"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core", "sourcework-runtime"],
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff", "reqwest"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core", "sourcework_runtime"],
        forbidden_transitive_packages: &["reqwest", "tauri", "axum"],
        reason: "sourcework-review may only depend on sourcework-{core,runtime} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, candle-*, reqwest, or git/forge adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-web",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-http",
            "sourcework-runtime",
            "sourcework-store",
        ],
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_http",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-web may only depend on sourcework-{core,http,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-sync",
        forbidden_packages: &["tauri", "sourcework", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[],
        forbidden_imports: &["tauri", "sourcework", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[],
        forbidden_transitive_packages: &["tauri"],
        reason: "sourcework-sync is a standalone service and may not depend on any sourcework-* crate, tauri*, candle-*, or git adapter crates",
    },
    CrateRule {
        crate_name: "sourcework-backup",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &["sourcework-core", "sourcework-runtime", "sourcework-store"],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &["sourcework_core", "sourcework_runtime", "sourcework_store"],
        forbidden_transitive_packages: &["reqwest", "tauri"],
        reason: "sourcework-backup may only depend on sourcework-{core,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, reqwest, candle-*, or git adapter crates)",
    },
    CrateRule {
        crate_name: "sourcework-explorer",
        forbidden_packages: &["tauri", "sourcework", "reqwest", "gix", "imara-diff"],
        forbidden_package_prefixes: &["sourcework-", "tauri-", "candle-"],
        allowed_packages: &[
            "sourcework-core",
            "sourcework-index",
            "sourcework-runtime",
            "sourcework-store",
        ],
        forbidden_imports: &["tauri", "sourcework", "reqwest", "gix", "imara_diff"],
        forbidden_import_prefixes: &["sourcework_", "tauri_", "candle_"],
        allowed_imports: &[
            "sourcework_core",
            "sourcework_index",
            "sourcework_runtime",
            "sourcework_store",
        ],
        forbidden_transitive_packages: &["reqwest", "tauri"],
        reason: "sourcework-explorer may only depend on sourcework-{core,index,runtime,store} among sourcework-* crates (no peer feature crates, sourcework-desktop, tauri*, reqwest, candle-*, or git adapter crates)",
    },
];

impl CrateRule {
    fn is_self_crate_package(&self, name: &str) -> bool {
        self.crate_name == name
    }

    fn forbids_package(&self, name: &str) -> bool {
        if self.is_self_crate_package(name) || self.allowed_packages.contains(&name) {
            return false;
        }
        self.forbidden_packages.contains(&name)
            || self
                .forbidden_package_prefixes
                .iter()
                .any(|prefix| name.starts_with(prefix))
    }

    fn is_self_crate_import(&self, name: &str) -> bool {
        self.crate_name.len() == name.len()
            && self
                .crate_name
                .bytes()
                .zip(name.bytes())
                .all(|(pkg, ident)| pkg == ident || (pkg == b'-' && ident == b'_'))
    }

    fn forbids_import(&self, name: &str) -> bool {
        if self.is_self_crate_import(name) || self.allowed_imports.contains(&name) {
            return false;
        }
        self.forbidden_imports.contains(&name)
            || self
                .forbidden_import_prefixes
                .iter()
                .any(|prefix| name.starts_with(prefix))
    }
}

/// Checks every crate source root whose parent directory matches one of `RULES`.
pub fn check(roots: &[PathBuf], failures: &mut usize) -> Result<(), Error> {
    let mut seen = HashSet::new();
    let mut lock_graphs: HashMap<PathBuf, HashMap<String, Vec<String>>> = HashMap::new();
    for src_root in roots {
        let canonical = src_root
            .canonicalize()
            .map_err(|e| format!("{}: {e}", src_root.display()))?;
        let Some(crate_dir) = canonical.parent() else {
            continue;
        };
        if !seen.insert(crate_dir.to_path_buf()) {
            continue;
        }
        let Some(crate_name) = crate_dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(rule) = RULES.iter().find(|rule| rule.crate_name == crate_name) else {
            continue;
        };
        let manifest = crate_dir.join("Cargo.toml");
        let manifest_text =
            fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
        for (line, pkg) in forbidden_manifest_deps(&manifest_text, rule) {
            eprintln!(
                "VIOLATION: {}:{} depends on {pkg} ({})",
                manifest.display(),
                line,
                rule.reason
            );
            *failures += 1;
        }
        if !rule.forbidden_transitive_packages.is_empty() {
            if let Some(lock_path) = find_lockfile(crate_dir) {
                if !lock_graphs.contains_key(&lock_path) {
                    let lock_text = fs::read_to_string(&lock_path)
                        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
                    lock_graphs.insert(lock_path.clone(), parse_cargo_lock(&lock_text));
                }
                if let Some(graph) = lock_graphs.get(&lock_path) {
                    for (forbidden, chain) in forbidden_transitive_deps(graph, rule) {
                        eprintln!(
                            "VIOLATION: {} transitively depends on forbidden package {forbidden} via {} ({})",
                            lock_path.display(),
                            chain.join(" -> "),
                            rule.reason
                        );
                        *failures += 1;
                    }
                }
            }
        }
        for dir_name in ["src", "tests", "examples"] {
            let dir = crate_dir.join(dir_name);
            if dir.is_dir() {
                check_source_dir(&dir, rule, failures)?;
            }
        }
        let build_script = crate_dir.join("build.rs");
        if build_script.is_file() {
            check_source_file(&build_script, rule, failures)?;
        }
    }
    Ok(())
}

/// Locates the workspace or standalone `Cargo.lock` governing `crate_dir`.
fn find_lockfile(crate_dir: &Path) -> Option<PathBuf> {
    let local = crate_dir.join("Cargo.lock");
    if local.is_file() {
        return Some(local);
    }
    let workspace = crate_dir.parent()?.parent()?.join("Cargo.lock");
    workspace.is_file().then_some(workspace)
}

/// Parses a `Cargo.lock` file into a map of `package_name -> direct dependency names`.
///
/// Multiple versions of the same package are merged by name so transitive checks
/// conservatively catch any version of a forbidden driver.
fn parse_cargo_lock(text: &str) -> HashMap<String, Vec<String>> {
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut current_name: Option<String> = None;
    let mut in_deps = false;

    for raw_line in text.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[package]]" {
            current_name = None;
            in_deps = false;
            continue;
        }
        if in_deps {
            if let Some(before_close) = line.strip_suffix(']') {
                collect_lock_dep_entries(before_close, current_name.as_deref(), &mut graph);
                in_deps = false;
            } else {
                collect_lock_dep_entries(line, current_name.as_deref(), &mut graph);
            }
            continue;
        }
        let Some((key, val)) = split_once_unquoted(line, '=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if key == "name" {
            if let Some(name) = parse_toml_string(val) {
                graph.entry(name.clone()).or_default();
                current_name = Some(name);
            }
        } else if key == "dependencies" {
            if let Some(rest) = val.strip_prefix('[') {
                if let Some(inner) = rest.strip_suffix(']') {
                    collect_lock_dep_entries(inner, current_name.as_deref(), &mut graph);
                } else {
                    collect_lock_dep_entries(rest, current_name.as_deref(), &mut graph);
                    in_deps = true;
                }
            }
        }
    }
    for deps in graph.values_mut() {
        deps.sort();
        deps.dedup();
    }
    graph
}

fn collect_lock_dep_entries(
    fragment: &str,
    owner: Option<&str>,
    graph: &mut HashMap<String, Vec<String>>,
) {
    let Some(owner) = owner else {
        return;
    };
    let entry = graph.entry(owner.to_string()).or_default();
    for raw_item in fragment.split(',') {
        let Some(spec) = parse_toml_string(raw_item.trim()) else {
            continue;
        };
        if let Some(dep_name) = spec.split_whitespace().next() {
            if !dep_name.is_empty() {
                entry.push(dep_name.to_string());
            }
        }
    }
}

/// Returns `(forbidden_package, shortest_dependency_chain)` for every forbidden
/// transitive dependency reachable from `rule.crate_name` in `graph`.
fn forbidden_transitive_deps(
    graph: &HashMap<String, Vec<String>>,
    rule: &CrateRule,
) -> Vec<(String, Vec<String>)> {
    if rule.forbidden_transitive_packages.is_empty() || !graph.contains_key(rule.crate_name) {
        return Vec::new();
    }
    let mut parent: HashMap<&str, &str> = HashMap::new();
    let mut visited: HashSet<&str> = HashSet::from([rule.crate_name]);
    let mut queue: VecDeque<&str> = VecDeque::from([rule.crate_name]);

    while let Some(current) = queue.pop_front() {
        let Some(deps) = graph.get(current) else {
            continue;
        };
        for dep in deps {
            let dep_str = dep.as_str();
            if visited.insert(dep_str) {
                parent.insert(dep_str, current);
                queue.push_back(dep_str);
            }
        }
    }

    let mut violations = Vec::new();
    for &forbidden in rule.forbidden_transitive_packages {
        if forbidden != rule.crate_name && visited.contains(forbidden) {
            let mut chain = vec![forbidden.to_string()];
            let mut cursor = forbidden;
            while let Some(&prev) = parent.get(cursor) {
                chain.push(prev.to_string());
                cursor = prev;
            }
            chain.reverse();
            violations.push((forbidden.to_string(), chain));
        }
    }
    violations
}

fn check_source_dir(dir: &Path, rule: &CrateRule, failures: &mut usize) -> Result<(), Error> {
    let mut directories = vec![dir.to_path_buf()];
    while let Some(current) = directories.pop() {
        let mut entries = fs::read_dir(&current)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()?;
        entries.sort();
        for path in entries {
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                check_source_file(&path, rule, failures)?;
            }
        }
    }
    Ok(())
}

fn check_source_file(path: &Path, rule: &CrateRule, failures: &mut usize) -> Result<(), Error> {
    let source = fs::read_to_string(path)?;
    let violations =
        inspect_imports(&source, rule).map_err(|e| format!("{}: {e}", path.display()))?;
    for (line, imported) in violations {
        eprintln!(
            "VIOLATION: {}:{} imports {imported} ({})",
            path.display(),
            line,
            rule.reason
        );
        *failures += 1;
    }
    Ok(())
}

/// Active TOML section while scanning a `Cargo.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Other,
    /// `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, or
    /// `[target.<cfg>.<kind>]`.
    DepTable,
    /// `[dependencies.<name>]` or `[target.<cfg>.<kind>.<name>]`.
    DepSubtable,
}

fn is_dep_kind(segment: &str) -> bool {
    matches!(
        segment,
        "dependencies" | "dev-dependencies" | "build-dependencies"
    )
}

/// Returns `(line_number, package_name)` for every forbidden dependency found in
/// a crate `Cargo.toml`.
fn forbidden_manifest_deps(text: &str, rule: &CrateRule) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut section = Section::Other;

    for (index, raw_line) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if rest.starts_with('[') {
                // Array-of-tables header such as `[[bin]]`.
                section = Section::Other;
                continue;
            }
            let Some(header) = rest.strip_suffix(']') else {
                section = Section::Other;
                continue;
            };
            let segments = split_toml_dotted(header.trim());
            let (next_section, subtable_dep) = classify_header(&segments);
            section = next_section;
            if let Some(dep) = subtable_dep {
                if rule.forbids_package(&dep) {
                    found.push((line_no, dep));
                }
            }
            continue;
        }

        let Some((raw_key, raw_val)) = split_once_unquoted(line, '=') else {
            continue;
        };
        let key_segments = split_toml_dotted(raw_key.trim());
        let val = raw_val.trim();

        match section {
            Section::Other => {}
            Section::DepTable => {
                if let Some(first) = key_segments.first() {
                    if rule.forbids_package(first) {
                        found.push((line_no, first.clone()));
                    }
                }
                if key_segments.len() >= 2 && key_segments.get(1).is_some_and(|s| s == "package") {
                    if let Some(pkg) = parse_toml_string(val) {
                        if rule.forbids_package(&pkg) {
                            found.push((line_no, pkg));
                        }
                    }
                } else if let Some(pkg) = inline_table_package(val) {
                    if rule.forbids_package(&pkg) {
                        found.push((line_no, pkg));
                    }
                }
            }
            Section::DepSubtable => {
                if key_segments.len() == 1 && key_segments[0] == "package" {
                    if let Some(pkg) = parse_toml_string(val) {
                        if rule.forbids_package(&pkg) {
                            found.push((line_no, pkg));
                        }
                    }
                }
            }
        }
    }
    found
}

fn classify_header(segments: &[String]) -> (Section, Option<String>) {
    match segments {
        [kind] if is_dep_kind(kind) => (Section::DepTable, None),
        [kind, dep] if is_dep_kind(kind) => (Section::DepSubtable, Some(dep.clone())),
        [target, _cfg, kind] if target == "target" && is_dep_kind(kind) => {
            (Section::DepTable, None)
        }
        [target, _cfg, kind, dep] if target == "target" && is_dep_kind(kind) => {
            (Section::DepSubtable, Some(dep.clone()))
        }
        _ => (Section::Other, None),
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

fn split_once_unquoted(text: &str, needle: char) -> Option<(&str, &str)> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in text.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else if ch == '"' {
            in_double = true;
        } else if ch == '\'' {
            in_single = true;
        } else if ch == needle {
            return Some((&text[..idx], &text[idx + ch.len_utf8()..]));
        }
    }
    None
}

fn split_toml_dotted(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((head, tail)) = split_once_unquoted(rest, '.') {
        let trimmed = head.trim();
        if !trimmed.is_empty() {
            parts.push(unquote_toml_key(trimmed));
        }
        rest = tail;
    }
    let trimmed = rest.trim();
    if !trimmed.is_empty() {
        parts.push(unquote_toml_key(trimmed));
    }
    parts
}

fn unquote_toml_key(key: &str) -> String {
    parse_toml_string(key).unwrap_or_else(|| key.to_string())
}

fn parse_toml_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else {
                out.push(ch);
            }
        }
        return Some(out);
    }
    if let Some(inner) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(inner.to_string());
    }
    None
}

fn inline_table_package(value: &str) -> Option<String> {
    let inner = value
        .trim()
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))?;
    for entry in split_inline_entries(inner) {
        let Some((key, val)) = split_once_unquoted(entry, '=') else {
            continue;
        };
        if unquote_toml_key(key.trim()) == "package" {
            return parse_toml_string(val);
        }
    }
    None
}

fn split_inline_entries(text: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let mut start = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth = 0usize;
    for (idx, ch) in text.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '{' | '[' => depth += 1,
                '}' | ']' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    entries.push(&text[start..idx]);
                    start = idx + 1;
                }
                _ => {}
            }
        }
    }
    entries.push(&text[start..]);
    entries
}

struct ImportVisitor<'a> {
    rule: &'a CrateRule,
    violations: Vec<(usize, String)>,
}

impl ImportVisitor<'_> {
    fn check_root(&mut self, segments: &[String], line: usize, allow_single: bool) {
        let Some(first) = segments.first() else {
            return;
        };
        if !allow_single && segments.len() < 2 {
            return;
        }
        if self.rule.forbids_import(first) {
            self.violations.push((line, segments.join("::")));
        }
    }

    fn use_tree(&mut self, tree: &UseTree, mut prefix: Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.use_tree(&path.tree, prefix);
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.use_tree(item, prefix.clone());
                }
            }
            UseTree::Name(name) => {
                prefix.push(name.ident.to_string());
                self.check_root(&prefix, name.ident.span().start().line, true);
            }
            UseTree::Rename(rename) => {
                prefix.push(rename.ident.to_string());
                self.check_root(&prefix, rename.ident.span().start().line, true);
            }
            UseTree::Glob(glob) => {
                self.check_root(&prefix, glob.star_token.span.start().line, true);
            }
        }
    }
}

impl<'ast> Visit<'ast> for ImportVisitor<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if attr.path().is_ident("derive") {
            if let Ok(paths) = attr.parse_args_with(
                syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
            ) {
                for path in paths {
                    let segments: Vec<String> =
                        path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let line = path
                        .segments
                        .first()
                        .map_or(1, |s| s.ident.span().start().line);
                    self.check_root(&segments, line, path.leading_colon.is_some());
                }
            }
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        let name = item.ident.to_string();
        if self.rule.forbids_import(&name) {
            self.violations.push((
                item.ident.span().start().line,
                format!("extern crate {name}"),
            ));
        }
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.use_tree(&item.tree, Vec::new());
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let line = path
            .segments
            .first()
            .map_or(1, |s| s.ident.span().start().line);
        self.check_root(&segments, line, path.leading_colon.is_some());
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        visit::visit_macro(self, mac);
        for (segments, leading_colon, line) in token_paths(mac.tokens.clone()) {
            self.check_root(&segments, line, leading_colon);
        }
    }
}

/// Checks every item in `source` (including `#[cfg(test)]`, since forbidden
/// crates are also forbidden in `[dev-dependencies]`).
fn inspect_imports(source: &str, rule: &CrateRule) -> Result<Vec<(usize, String)>, syn::Error> {
    let ast = syn::parse_file(source)?;
    let mut visitor = ImportVisitor {
        rule,
        violations: Vec::new(),
    };
    visitor.visit_file(&ast);
    Ok(visitor.violations)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_for(name: &str) -> &'static CrateRule {
        RULES
            .iter()
            .find(|rule| rule.crate_name == name)
            .expect("rule exists")
    }

    #[test]
    fn manifest_check_catches_direct_renamed_subtable_target_and_ignores_comments() {
        let manifest = r#"
[package]
name = "sourcework-hub"

[dependencies]
# sqlx = "0.8"
sourcework-core = { path = "../sourcework-core" }
db = { package = "sqlx", version = "0.8" }
axum.workspace = true
"reqwest" = "0.12"
serde = "1.0" # package = "tauri"

[dev-dependencies.rmcp]
version = "0.1"

[target.'cfg(unix)'.dependencies]
hyper = "1"
alias = { package = "sourcework-desktop", path = "../sourcework-desktop" }

[dependencies.custom_alias]
package = "tauri"
version = "2"

[features]
default = []
"#;
        let found: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-hub"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(
            found,
            vec![
                "sourcework-core",
                "sqlx",
                "axum",
                "reqwest",
                "rmcp",
                "hyper",
                "sourcework-desktop",
                "tauri",
            ]
        );
    }

    #[test]
    fn manifest_check_enforces_mcp_and_stdio_rules() {
        let mcp_manifest = r#"
[dependencies]
sourcework-hub = { path = "../sourcework-hub" }
axum = { workspace = true }
sqlx = { workspace = true }
tauri = "2"
sourcework-desktop = { path = "../sourcework-desktop" }
"#;
        let found: Vec<String> = forbidden_manifest_deps(mcp_manifest, rule_for("sourcework-mcp"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(found, vec!["sqlx", "tauri", "sourcework-desktop"]);

        let stdio_manifest = r#"
[dependencies]
reqwest = "0.12"
sourcework-core = { path = "../sourcework-core" }
hub = { package = "sourcework-hub", path = "../sourcework-hub" }
sourcework-mcp = { path = "../sourcework-mcp" }
"#;
        let found: Vec<String> =
            forbidden_manifest_deps(stdio_manifest, rule_for("sourcework-mcp-stdio"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(
            found,
            vec!["sourcework-core", "sourcework-hub", "sourcework-mcp"]
        );
    }

    #[test]
    fn manifest_check_keeps_llm_off_all_tauri_and_desktop() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sqlx = { workspace = true }
tauri-utils = "2.9.3"
tauri = "2"

[dev-dependencies]
shell = { package = "sourcework-desktop", path = "../sourcework-desktop" }
"#;
        let found: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-llm"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(found, vec!["tauri-utils", "tauri", "sourcework-desktop"]);
    }

    #[test]
    fn import_check_keeps_llm_off_all_tauri_and_desktop() {
        let source = r#"
use sourcework_core::shared::error::AppError;
use sqlx::SqlitePool;
use tauri_utils::platform;
use tauri::AppHandle;
use sourcework_desktop::features;
fn paths() {
    let _ = tauri_utils::platform::current_exe();
    let _ = sourcework::container();
}
"#;
        let found: Vec<String> = inspect_imports(source, rule_for("sourcework-llm"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            found,
            vec![
                "tauri_utils::platform",
                "tauri::AppHandle",
                "sourcework_desktop::features",
                "tauri_utils::platform::current_exe",
                "sourcework::container",
            ]
        );
    }

    #[test]
    fn audio_rule_catches_app_tauri_and_sqlx_dependencies_and_imports() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-desktop = { path = "../sourcework-desktop" }
app = { package = "sourcework", path = "../sourcework-desktop" }
tauri = "2"
tauri-plugin-shell = "2.0"
sqlx = { workspace = true }
"#;
        let found: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-audio"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(
            found,
            vec![
                "sourcework-desktop",
                "sourcework",
                "tauri",
                "tauri-plugin-shell",
                "sqlx",
            ]
        );

        let source = r#"
use sourcework_core::domain::DocumentId;
use sourcework_desktop::container;
use sourcework::features;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;
use sqlx::SqlitePool;
"#;
        let found: Vec<String> = inspect_imports(source, rule_for("sourcework-audio"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            found,
            vec![
                "sourcework_desktop::container",
                "sourcework::features",
                "tauri::AppHandle",
                "tauri_plugin_shell::ShellExt",
                "sqlx::SqlitePool",
            ]
        );
    }

    #[test]
    fn import_check_catches_use_extern_path_derive_macro_and_allows_locals() {
        let source = r#"
use sourcework_core::domain::DocumentId;
use sqlx::{Pool, query as q};
use ::tauri::Window;
use axum as web;
extern crate reqwest as client;
#[derive(rmcp::Schemars)]
struct Req;
fn local_vars() {
    let axum = 1;
    let _ = axum;
    let _ = hyper::StatusCode::OK;
    wrap!(sourcework_desktop::foo);
}
#[cfg(test)]
mod tests {
    use sourcework::container;
}
"#;
        let found: Vec<String> = inspect_imports(source, rule_for("sourcework-hub"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            found,
            vec![
                "sourcework_core::domain::DocumentId",
                "sqlx::Pool",
                "sqlx::query",
                "tauri::Window",
                "axum",
                "extern crate reqwest",
                "rmcp::Schemars",
                "hyper::StatusCode::OK",
                "sourcework_desktop::foo",
                "sourcework::container",
            ]
        );
    }

    #[test]
    fn import_check_forbids_all_sourcework_crates_in_stdio_bridge() {
        let source = r#"
use std::io;
use sourcework_core::x;
use sourcework_hub::y;
use sourcework_mcp::z;
use sourcework::w;
"#;
        let found: Vec<String> = inspect_imports(source, rule_for("sourcework-mcp-stdio"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            found,
            vec![
                "sourcework_core::x",
                "sourcework_hub::y",
                "sourcework_mcp::z",
                "sourcework::w",
            ]
        );
    }

    #[test]
    fn non_desktop_crates_forbid_tauri_and_tauri_prefixed_deps_and_imports() {
        let manifest = r#"
[dependencies]
tauri = "2"
tauri-utils = "2.9.3"
serde = "1"
"#;
        let source = r#"
use tauri::Manager;
use tauri_utils::platform::current_exe;
"#;
        for crate_name in [
            "sourcework-core",
            "sourcework-learning",
            "sourcework-index",
            "sourcework-indexing",
            "sourcework-store",
            "sourcework-llm",
            "sourcework-audio",
            "sourcework-git",
            "sourcework-forge",
            "sourcework-hub",
            "sourcework-hub-server",
            "sourcework-mcp",
            "sourcework-mcp-stdio",
            "sourcework-chat",
            "sourcework-review",
            "sourcework-web",
            "sourcework-sync",
            "sourcework-backup",
            "sourcework-explorer",
        ] {
            let rule = rule_for(crate_name);
            let deps: Vec<String> = forbidden_manifest_deps(manifest, rule)
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
            assert_eq!(deps, vec!["tauri", "tauri-utils"], "{crate_name} manifest");

            let imports: Vec<String> = inspect_imports(source, rule)
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
            assert_eq!(
                imports,
                vec!["tauri::Manager", "tauri_utils::platform::current_exe"],
                "{crate_name} imports"
            );
        }
    }

    #[test]
    fn llm_forbids_all_tauri_crates_and_heavy_non_owned_crates() {
        let manifest = r#"
[dependencies]
tauri-utils = "2.9.3"
tauri-plugin-shell = "2"
tauri-runtime = "2"
tauri-specta = "2"
tauri-build = "2"
candle-core = "0.11"
gix = "0.91"
imara-diff = "0.2"
sourcework = { path = "../sourcework-desktop" }
"#;
        let found: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-llm"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(
            found,
            vec![
                "tauri-utils",
                "tauri-plugin-shell",
                "tauri-runtime",
                "tauri-specta",
                "tauri-build",
                "candle-core",
                "gix",
                "imara-diff",
                "sourcework",
            ]
        );

        let source = r#"
use tauri_utils::platform::current_exe;
use tauri_plugin_shell::ShellExt;
use tauri_runtime::Runtime;
use tauri_specta::Builder;
use candle_core::Device;
use gix::Repository;
"#;
        let found: Vec<String> = inspect_imports(source, rule_for("sourcework-llm"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            found,
            vec![
                "tauri_utils::platform::current_exe",
                "tauri_plugin_shell::ShellExt",
                "tauri_runtime::Runtime",
                "tauri_specta::Builder",
                "candle_core::Device",
                "gix::Repository",
            ]
        );
    }

    #[test]
    fn chat_review_and_web_forbid_desktop_tauri_and_unauthorized_heavy_crates() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
tauri = "2"
tauri-plugin-dialog = "2"
sourcework-desktop = { path = "../sourcework-desktop" }
app = { package = "sourcework", path = "../sourcework-desktop" }
candle-core = "0.11"
gix = "0.91"
imara-diff = "0.2"
"#;
        let source = r#"
use sourcework_core::domain::DocumentId;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use sourcework_desktop::container;
use sourcework::features;
use candle_nn::VarBuilder;
use gix::Repository;
use imara_diff::Diff;
"#;
        for name in [
            "sourcework-backup",
            "sourcework-chat",
            "sourcework-explorer",
            "sourcework-review",
            "sourcework-web",
        ] {
            let deps: Vec<String> = forbidden_manifest_deps(manifest, rule_for(name))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
            assert_eq!(
                deps,
                vec![
                    "tauri",
                    "tauri-plugin-dialog",
                    "sourcework-desktop",
                    "sourcework",
                    "candle-core",
                    "gix",
                    "imara-diff",
                ],
                "{name} manifest"
            );

            let imports: Vec<String> = inspect_imports(source, rule_for(name))
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
            assert_eq!(
                imports,
                vec![
                    "tauri::AppHandle",
                    "tauri_plugin_dialog::DialogExt",
                    "sourcework_desktop::container",
                    "sourcework::features",
                    "candle_nn::VarBuilder",
                    "gix::Repository",
                    "imara_diff::Diff",
                ],
                "{name} imports"
            );
        }
    }

    #[test]
    fn review_rule_forbids_reqwest_and_direct_git_or_forge_adapters() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
reqwest = "0.12"
sourcework-git = { path = "../sourcework-git" }
sourcework-forge = { path = "../sourcework-forge" }
"#;
        let deps: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-review"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(deps, vec!["reqwest", "sourcework-git", "sourcework-forge"]);

        let source = r#"
use reqwest::Client;
use sourcework_git::GixOpener;
use sourcework_forge::ForgeRegistry;
"#;
        let imports: Vec<String> = inspect_imports(source, rule_for("sourcework-review"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            imports,
            vec![
                "reqwest::Client",
                "sourcework_git::GixOpener",
                "sourcework_forge::ForgeRegistry",
            ]
        );
    }

    #[test]
    fn check_enforces_sourcework_core_rule_and_deduplicates_roots() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "sourcework-crate-boundaries-core-{}-{unique}",
            std::process::id()
        ));
        let core_dir = base.join("sourcework-core");
        let core_src = core_dir.join("src");
        fs::create_dir_all(&core_src).unwrap();
        fs::write(
            core_dir.join("Cargo.toml"),
            "[package]\nname = \"sourcework-core\"\n[dependencies]\ntauri = \"2\"\n",
        )
        .unwrap();
        fs::write(core_src.join("lib.rs"), "use tauri::Manager;\n").unwrap();

        let mut failures = 0;
        let result = check(&[core_src.clone(), core_src], &mut failures);
        fs::remove_dir_all(&base).unwrap();
        result.unwrap();
        assert_eq!(failures, 2, "manifest + source, checked once");
    }

    #[test]
    fn manifest_check_keeps_the_app_and_tauri_out_of_indexing_and_store() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-store = { path = "../sourcework-store" }
sqlx = { workspace = true }
tauri = "2"

[dev-dependencies]
app = { package = "sourcework-desktop", path = "../sourcework-desktop" }
"#;
        for name in ["sourcework-indexing", "sourcework-store"] {
            let found: Vec<String> = forbidden_manifest_deps(manifest, rule_for(name))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
            assert_eq!(found, vec!["tauri", "sourcework-desktop"], "{name}");
        }
    }

    #[test]
    fn import_check_keeps_the_app_and_tauri_out_of_indexing_and_store() {
        let source = r#"
use sourcework_core::domain::DocumentId;
use sourcework_store::document::DocumentRepository;
use sqlx::SqlitePool;
use tauri::AppHandle;
use sourcework::container;
fn run() {
    let _ = sourcework_desktop::run;
}
"#;
        for name in ["sourcework-indexing", "sourcework-store"] {
            let found: Vec<String> = inspect_imports(source, rule_for(name))
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
            assert_eq!(
                found,
                vec![
                    "tauri::AppHandle",
                    "sourcework::container",
                    "sourcework_desktop::run",
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn leaf_crates_forbid_all_sourcework_prefix_deps_and_mcp_allows_only_hub() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-hub = { path = "../sourcework-hub" }
sourcework-store = { path = "../sourcework-store" }
sourcework-chat = { path = "../sourcework-chat" }
sourcework-sync = { path = "../sourcework-sync" }
"#;
        let source = r#"
use sourcework_core::domain::DocumentId;
use sourcework_hub::Hub;
use sourcework_mcp::router;
use sourcework_store::document::DocumentRepository;
use sourcework_chat::conversation::dto::MessageDto;
use sourcework_sync::config::AppConfig;
"#;
        for (crate_name, expected_deps, expected_imports) in [
            (
                "sourcework-core",
                vec![
                    "sourcework-hub",
                    "sourcework-store",
                    "sourcework-chat",
                    "sourcework-sync",
                ],
                vec![
                    "sourcework_hub::Hub",
                    "sourcework_mcp::router",
                    "sourcework_store::document::DocumentRepository",
                    "sourcework_chat::conversation::dto::MessageDto",
                    "sourcework_sync::config::AppConfig",
                ],
            ),
            (
                "sourcework-hub",
                vec![
                    "sourcework-core",
                    "sourcework-store",
                    "sourcework-chat",
                    "sourcework-sync",
                ],
                vec![
                    "sourcework_core::domain::DocumentId",
                    "sourcework_mcp::router",
                    "sourcework_store::document::DocumentRepository",
                    "sourcework_chat::conversation::dto::MessageDto",
                    "sourcework_sync::config::AppConfig",
                ],
            ),
            (
                "sourcework-sync",
                vec![
                    "sourcework-core",
                    "sourcework-hub",
                    "sourcework-store",
                    "sourcework-chat",
                ],
                vec![
                    "sourcework_core::domain::DocumentId",
                    "sourcework_hub::Hub",
                    "sourcework_mcp::router",
                    "sourcework_store::document::DocumentRepository",
                    "sourcework_chat::conversation::dto::MessageDto",
                ],
            ),
        ] {
            let deps: Vec<String> = forbidden_manifest_deps(manifest, rule_for(crate_name))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
            assert_eq!(deps, expected_deps, "{crate_name} manifest");
            let imports: Vec<String> = inspect_imports(source, rule_for(crate_name))
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
            assert_eq!(imports, expected_imports, "{crate_name} imports");
        }

        let mcp_deps: Vec<String> = forbidden_manifest_deps(manifest, rule_for("sourcework-mcp"))
            .into_iter()
            .map(|(_, pkg)| pkg)
            .collect();
        assert_eq!(
            mcp_deps,
            vec![
                "sourcework-core",
                "sourcework-store",
                "sourcework-chat",
                "sourcework-sync"
            ]
        );

        let mcp_imports: Vec<String> = inspect_imports(source, rule_for("sourcework-mcp"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            mcp_imports,
            vec![
                "sourcework_core::domain::DocumentId",
                "sourcework_store::document::DocumentRepository",
                "sourcework_chat::conversation::dto::MessageDto",
                "sourcework_sync::config::AppConfig",
            ]
        );
    }

    #[test]
    fn check_scans_examples_and_build_rs_in_addition_to_src_and_tests() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "sourcework-crate-boundaries-examples-build-{}-{unique}",
            std::process::id()
        ));
        let crate_dir = base.join("sourcework-core");
        let src_dir = crate_dir.join("src");
        let examples_dir = crate_dir.join("examples");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&examples_dir).unwrap();
        fs::write(
            crate_dir.join("Cargo.toml"),
            "[package]\nname = \"sourcework-core\"\n",
        )
        .unwrap();
        fs::write(src_dir.join("lib.rs"), "pub fn ok() {}\n").unwrap();
        fs::write(
            examples_dir.join("demo.rs"),
            "use sourcework_hub::Hub;\nfn main() {}\n",
        )
        .unwrap();
        fs::write(
            crate_dir.join("build.rs"),
            "use tauri_build::build;\nfn main() { build(); }\n",
        )
        .unwrap();

        let mut failures = 0;
        let result = check(&[src_dir], &mut failures);
        fs::remove_dir_all(&base).unwrap();
        result.unwrap();
        assert_eq!(failures, 2, "one in examples/demo.rs and one in build.rs");
    }

    #[test]
    fn hub_server_forbids_tauri_desktop_heavy_peers_and_rquickjs() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-store = { path = "../sourcework-store" }
sourcework-hub = { path = "../sourcework-hub" }
sourcework-mcp = { path = "../sourcework-mcp" }
axum = "0.8"
sqlx = "0.9"
tauri = "2"
tauri-plugin-shell = "2"
sourcework-desktop = { path = "../sourcework-desktop" }
sourcework = { path = "../sourcework-desktop" }
sourcework-audio = { path = "../sourcework-audio" }
sourcework-learning = { path = "../sourcework-learning" }
sourcework-git = { path = "../sourcework-git" }
sourcework-forge = { path = "../sourcework-forge" }
rquickjs = "0.15"
candle-core = "0.11"
"#;
        let found: Vec<String> =
            forbidden_manifest_deps(manifest, rule_for("sourcework-hub-server"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(
            found,
            vec![
                "tauri",
                "tauri-plugin-shell",
                "sourcework-desktop",
                "sourcework",
                "sourcework-audio",
                "sourcework-learning",
                "sourcework-git",
                "sourcework-forge",
                "rquickjs",
                "candle-core",
            ]
        );

        let source = r#"
use sourcework_hub::Hub;
use sourcework_mcp::router;
use tauri::AppHandle;
use sourcework::interfaces::di::Container;
use sourcework_learning::Engine;
use rquickjs::Runtime;
"#;
        let imports: Vec<String> = inspect_imports(source, rule_for("sourcework-hub-server"))
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect();
        assert_eq!(
            imports,
            vec![
                "tauri::AppHandle",
                "sourcework::interfaces::di::Container",
                "sourcework_learning::Engine",
                "rquickjs::Runtime",
            ]
        );
    }

    #[test]
    fn feature_crates_forbid_peer_feature_deps_dev_deps_and_imports() {
        let explorer_manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-index = { path = "../sourcework-index" }
sourcework-store = { path = "../sourcework-store" }
sourcework-web = { path = "../sourcework-web" }

[dev-dependencies]
sourcework-chat = { path = "../sourcework-chat", features = ["test-support"] }
"#;
        let explorer_deps: Vec<String> =
            forbidden_manifest_deps(explorer_manifest, rule_for("sourcework-explorer"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(explorer_deps, vec!["sourcework-web", "sourcework-chat"]);

        let explorer_source = r#"
use sourcework_core::shared::persistence::Database;
use sourcework_index::passage_index::PassageStore;
use sourcework_store::memory_page::corrections_follow_chats_tx;
use sourcework_chat::conversation::repository::ConversationRepository;
use sourcework_backup::archive::restore::ArchiveRestorer;
"#;
        let explorer_imports: Vec<String> =
            inspect_imports(explorer_source, rule_for("sourcework-explorer"))
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
        assert_eq!(
            explorer_imports,
            vec![
                "sourcework_chat::conversation::repository::ConversationRepository",
                "sourcework_backup::archive::restore::ArchiveRestorer",
            ]
        );

        let backup_manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sourcework-store = { path = "../sourcework-store" }
sourcework-chat = { path = "../sourcework-chat" }

[dev-dependencies]
sourcework-indexing = { path = "../sourcework-indexing" }
"#;
        let backup_deps: Vec<String> =
            forbidden_manifest_deps(backup_manifest, rule_for("sourcework-backup"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(backup_deps, vec!["sourcework-chat", "sourcework-indexing"]);

        let backup_source = r#"
use sourcework_core::shared::persistence::Database;
use sourcework_store::document::DocumentRepository;
use sourcework_indexing::library_owner::may_sweep;
"#;
        let backup_imports: Vec<String> =
            inspect_imports(backup_source, rule_for("sourcework-backup"))
                .unwrap()
                .into_iter()
                .map(|(_, item)| item)
                .collect();
        assert_eq!(
            backup_imports,
            vec!["sourcework_indexing::library_owner::may_sweep"]
        );

        // Audio allows candle-* and sourcework-core, but forbids peer feature crates.
        let audio_manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
candle-core = "=0.11.1"
sourcework-llm = { path = "../sourcework-llm" }

[dev-dependencies]
sourcework-store = { path = "../sourcework-store" }
"#;
        let audio_deps: Vec<String> =
            forbidden_manifest_deps(audio_manifest, rule_for("sourcework-audio"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(audio_deps, vec!["sourcework-llm", "sourcework-store"]);
    }

    #[test]
    fn self_crate_dev_dependency_and_import_are_allowed() {
        let manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }

[dev-dependencies]
sourcework-core = { path = "../sourcework-core", features = ["test-support"] }
sourcework-forge = { path = ".", features = ["test-support"] }
"#;
        assert!(
            forbidden_manifest_deps(manifest, rule_for("sourcework-forge")).is_empty(),
            "self-crate dev-dependency for test-support must be allowed"
        );

        let source = r#"
use sourcework_core::application::ports::review::ForgePort;
use sourcework_forge::ForgeRegistry;
"#;
        assert!(
            inspect_imports(source, rule_for("sourcework-forge"))
                .unwrap()
                .is_empty(),
            "self-crate import in integration tests must be allowed"
        );

        let peer_dev_dep = r#"
[dev-dependencies]
sourcework-forge = { path = ".", features = ["test-support"] }
sourcework-git = { path = "../sourcework-git" }
"#;
        let found: Vec<String> =
            forbidden_manifest_deps(peer_dev_dep, rule_for("sourcework-forge"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(found, vec!["sourcework-git"]);
    }

    #[test]
    fn core_runtime_and_http_boundaries_separate_pure_from_infra() {
        let core_manifest = r#"
[dependencies]
serde = "1"
sqlx = "0.9"
reqwest = "0.12"
rustls = "0.23"
sysinfo = "0.40"
notify-debouncer-full = "0.3"
objc2 = "0.6"
windows = "0.52"
libc = "0.2"
sourcework-runtime = { path = "../sourcework-runtime" }
"#;
        let core_found: Vec<String> =
            forbidden_manifest_deps(core_manifest, rule_for("sourcework-core"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(
            core_found,
            vec![
                "sqlx",
                "reqwest",
                "rustls",
                "sysinfo",
                "notify-debouncer-full",
                "objc2",
                "windows",
                "libc",
                "sourcework-runtime",
            ]
        );

        let runtime_manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
sqlx = "0.9"
reqwest = "0.12"
axum = "0.8"
tauri = "2"
sourcework-store = { path = "../sourcework-store" }
"#;
        let runtime_found: Vec<String> =
            forbidden_manifest_deps(runtime_manifest, rule_for("sourcework-runtime"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(
            runtime_found,
            vec!["reqwest", "axum", "tauri", "sourcework-store"]
        );

        let http_manifest = r#"
[dependencies]
sourcework-core = { path = "../sourcework-core" }
reqwest = "0.12"
sqlx = "0.9"
sourcework-runtime = { path = "../sourcework-runtime" }
tauri = "2"
"#;
        let http_found: Vec<String> =
            forbidden_manifest_deps(http_manifest, rule_for("sourcework-http"))
                .into_iter()
                .map(|(_, pkg)| pkg)
                .collect();
        assert_eq!(http_found, vec!["sqlx", "sourcework-runtime", "tauri"]);
    }

    #[test]
    fn lockfile_transitive_check_catches_leaked_drivers_with_shortest_chain() {
        let lock = r#"
version = 4

[[package]]
name = "sourcework-audio"
version = "1.0.0"
dependencies = [
 "sourcework-core",
]

[[package]]
name = "sourcework-core"
version = "1.0.0"
dependencies = [
 "sqlx 0.9.1",
]

[[package]]
name = "sqlx"
version = "0.9.1"
dependencies = [
 "libsqlite3-sys",
]

[[package]]
name = "libsqlite3-sys"
version = "0.39.0"

[[package]]
name = "sourcework-git"
version = "1.0.0"
dependencies = [
 "gix",
]

[[package]]
name = "gix"
version = "0.91.0"
"#;
        let graph = parse_cargo_lock(lock);
        let audio_hits = forbidden_transitive_deps(&graph, rule_for("sourcework-audio"));
        assert_eq!(
            audio_hits,
            vec![
                (
                    "sqlx".to_string(),
                    vec![
                        "sourcework-audio".to_string(),
                        "sourcework-core".to_string(),
                        "sqlx".to_string(),
                    ],
                ),
                (
                    "libsqlite3-sys".to_string(),
                    vec![
                        "sourcework-audio".to_string(),
                        "sourcework-core".to_string(),
                        "sqlx".to_string(),
                        "libsqlite3-sys".to_string(),
                    ],
                ),
            ]
        );
        assert!(
            forbidden_transitive_deps(&graph, rule_for("sourcework-git")).is_empty(),
            "clean git crate must pass transitive check"
        );
    }
}
