// Production code denies these lints in the workspace manifest. Tests may use
// panics and unwraps as assertion failure signals.
#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

//! # sourcework-git
//!
//! Reads git repositories for Review (docs/design/2026-12-11-review.md §6).
//!
//! The crate implements three of sourcework-core's ports: [`GixOpener`] opens a
//! repository (`GitOpenerPort`) and hands back one that answers every question
//! Review asks (`GitRepositoryPort`), and [`ImaraDiff`] diffs two texts
//! (`TextDiffPort`). It is the only crate that names gix or imara-diff, and the
//! composition root is the only code that names this one.
//!
//! **Read-only, and it runs nothing.** Nothing here writes an object, a ref,
//! the index, the configuration, a lock file or a worktree file, and nothing
//! spawns a process:
//!
//! - A repository is opened with the config sections that name programs
//!   (`filter.<driver>`, `diff.<driver>`) removed from memory, so a
//!   `.gitattributes` line naming `filter=lfs` or a text-conversion driver
//!   can't make gix run one. Attributes are read, and reported, never acted on.
//! - `core.symlinks` is pinned when the config leaves it unset; otherwise gix
//!   decides by creating a temporary symlink in the worktree.
//! - Every handle keeps object writes in memory, and the status walk's index
//!   updates are discarded, never written back.
//! - A worktree file is opened only through the folder's scope: a path that
//!   goes through a symlinked folder out of the repository is refused. A
//!   symlink itself is read as the path it points to, as git stores it, and
//!   never followed.
//! - Of the person's git config only `core.autocrlf`, `core.ignorecase`,
//!   `diff.renames` and `status.showUntrackedFiles` can change what a review
//!   shows.

mod blobs;
mod changes;
mod core;
mod diff;
mod history;
mod ids;
mod remotes;
mod renames;
mod repo;
mod treediff;
mod worktree;

use core::{config, error, fingerprint, limits};
use history::{blame, lookup, refs, resolve};
use worktree::{attributes, ignored, view};

pub use diff::ImaraDiff;

use repo::GixRepository;
use sourcework_core::application::ports::git_repository::{GitOpenerPort, GitRepositoryPort};
use sourcework_core::shared::error::Result;
use std::path::Path;
use std::sync::Arc;

/// Opens repositories with gix.
#[derive(Debug, Clone, Copy, Default)]
pub struct GixOpener {
    isolate_user_config: bool,
}

impl GixOpener {
    pub const fn new() -> Self {
        Self {
            isolate_user_config: false,
        }
    }

    /// Opens repositories without reading user, XDG, or system git config so
    /// tests remain hermetic without mutating process-wide environment variables.
    pub const fn isolated() -> Self {
        Self {
            isolate_user_config: true,
        }
    }
}

impl GitOpenerPort for GixOpener {
    fn open(&self, path: &Path) -> Result<Arc<dyn GitRepositoryPort>> {
        Ok(Arc::new(GixRepository::open(
            path,
            self.isolate_user_config,
        )?))
    }
}
