//! The full vault rescan, and the guard that stops it deleting notes when the vault looks half-synced.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::{DateTime, Utc};

use sourcework_core::application::contracts::notes::NoteTimestampRecord;
use sourcework_core::application::ports::WorkspaceNotesPort;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::persistence::timestamps::parse_db_timestamp;
use sourcework_runtime::persistence::Database;

use super::{
    import_one_outcome, is_set_aside_conflict_file, AppHandleCell, ImportOutcome, RescanLock,
    WriteSuppressionRegistry,
};
use crate::features::vault::events::{emit_note_imported, emit_rescan_blocked};
use crate::features::vault::repository::{self, mirrored_folder};
use crate::features::vault::writeback::{
    safe_note_id, spawn_delete_workspace_note, VaultWriterHandle,
};

const RESCAN_SEEN_CHUNK: usize = 250;
const DB_PAGE: i64 = 128;

/// How old a note without a file must be before its file counts as deleted: a
/// newer one may still be waiting for its first write to the vault.
const CREATION_GRACE: chrono::Duration = chrono::Duration::seconds(30);

/// Catches edits the watcher dropped (sleep/wake, AV interference, etc.).
/// Idempotent. Frontend invokes on window focus.
///
/// The database owns the notes; the files only get to *suggest* deletions, and
/// only when the evidence is coherent. An empty `notes/` directory is not proof
/// the user deleted their notes: it is the normal appearance of a Dropbox or
/// iCloud folder whose contents haven't arrived, a partially mounted volume, or
/// a sync client mid-move. So the missing notes are counted before any is
/// deleted, and [`ghost_sweep_block_reason`] decides from the count.
pub async fn rescan_vault(
    database: Database,
    vault_root: PathBuf,
    suppression: WriteSuppressionRegistry,
    rescan_lock: &RescanLock,
    app_handle: AppHandleCell,
    background: Arc<BackgroundTasks>,
    vault_writer: Option<&VaultWriterHandle>,
) -> Result<RescanSummary> {
    let notes_dir = vault_root.join("notes");
    // repository-barrier-allow: rescan reconciles the configured vault resource with its repository.
    if !notes_dir.exists() {
        return Ok(RescanSummary::default());
    }

    let _rescan_lock = rescan_lock.0.lock().await;
    mirrored_folder::follow_folder(&database, &vault_root)
        .await
        .map_err(|e| e.with_context("focus-rescan: could not follow the vault folder"))?;
    let (run_id, total_rows) = repository::begin_rescan(&database)
        .await
        .map_err(|e| e.with_context("focus-rescan: repository setup failed"))?;
    let total_rows = total_rows as usize;
    let mut membership_guard = RescanMembershipGuard {
        database: database.clone(),
        run_id: run_id.clone(),
        active: true,
        background,
    };
    let rescan = Rescan {
        database: &database,
        run_id: &run_id,
        notes_dir,
        app_handle: &app_handle,
        vault_writer,
    };

    let Walk {
        scanned,
        imported,
        complete,
    } = rescan.import_changed_files(&suppression).await?;

    // One moment for both passes, so no note is deleted that was not counted.
    let now = Utc::now();
    let candidates = rescan.count_missing(now).await?;
    // The folder can be changed while this walks the one before it.
    let same_folder = mirrored_folder::mirrors_into(&database, &vault_root).await?;
    if !same_folder {
        tracing::info!("focus-rescan: the vault folder changed during the walk; deleting nothing");
        return Ok(RescanSummary {
            scanned,
            imported,
            deleted: 0,
        });
    }
    if let Some(reason) = ghost_sweep_block_reason(complete, scanned, candidates, total_rows) {
        tracing::error!(
            scanned,
            candidates,
            total_rows,
            reason,
            "focus-rescan: refusing ghost-sweep; vault looks incomplete rather than edited"
        );
        emit_rescan_blocked(&app_handle, reason, candidates, total_rows);
        let _ = repository::finish_rescan(&database, &run_id).await;
        membership_guard.active = false;
        return Ok(RescanSummary {
            scanned,
            imported,
            deleted: 0,
        });
    }
    let deleted = rescan.delete_missing(now).await?;

    repository::finish_rescan(&database, &run_id)
        .await
        .map_err(|e| e.with_context("focus-rescan: membership cleanup failed"))?;
    membership_guard.active = false;

    if imported > 0 || deleted > 0 {
        tracing::info!(scanned, imported, deleted, "focus-rescan complete");
    } else {
        tracing::debug!(scanned, "focus-rescan: no divergence");
    }

    Ok(RescanSummary {
        scanned,
        imported,
        deleted,
    })
}

/// One pass over the vault. The ids of the notes whose files it meets are kept
/// in the database under `run_id`, so memory stays bounded however many there
/// are; the notes missing from that list are the ones without a file.
struct Rescan<'a> {
    database: &'a Database,
    run_id: &'a str,
    notes_dir: PathBuf,
    app_handle: &'a AppHandleCell,
    vault_writer: Option<&'a VaultWriterHandle>,
}

/// What the walk over the notes directory found.
struct Walk {
    scanned: usize,
    imported: usize,
    /// Whether it reached the end. One cut short never met some files, and
    /// deleting their notes would delete live ones.
    complete: bool,
}

impl Rescan<'_> {
    /// Import every file newer than its note, and record every note that has
    /// a file.
    async fn import_changed_files(&self, suppression: &WriteSuppressionRegistry) -> Result<Walk> {
        // repository-barrier-allow: rescan enumerates the configured vault resource.
        let mut entries = tokio::fs::read_dir(&self.notes_dir)
            .await
            .map_err(|e| AppError::FileSystem(format!("focus-rescan: read_dir failed: {e}")))?;
        let mut walk = Walk {
            scanned: 0,
            imported: 0,
            complete: false,
        };
        let mut seen: Vec<String> = Vec::with_capacity(RESCAN_SEEN_CHUNK);
        let notes = repository::workspace_notes(self.database);

        loop {
            let entry = match entries.next_entry().await {
                Ok(Some(entry)) => entry,
                Ok(None) => {
                    walk.complete = true;
                    break;
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "focus-rescan: directory walk failed part-way; ghost-sweep will be skipped"
                    );
                    break;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("md")
                || is_set_aside_conflict_file(&path)
            {
                continue;
            }
            walk.scanned += 1;
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };

            // Seen even when it is not imported below: the note has a file.
            self.record_seen(&mut seen, id).await?;
            if self.has_pending_write(id).await
                || suppression.was_just_written(&path).await
                || !is_newer_than_note(&notes, &entry, id).await?
            {
                continue;
            }
            let outcome =
                import_one_outcome(&path, self.database, self.app_handle, self.vault_writer).await;
            let note_id = match outcome {
                ImportOutcome::Imported(note_id) => {
                    walk.imported += 1;
                    note_id
                }
                ImportOutcome::UnchangedOrSkipped(note_id) => note_id,
                ImportOutcome::Ignored => continue,
            };
            // A note renamed in Finder keeps its id, which is not the file's name.
            if note_id != id {
                self.record_seen(&mut seen, &note_id).await?;
            }
        }

        self.flush_seen(&mut seen).await?;
        Ok(walk)
    }

    async fn record_seen(&self, seen: &mut Vec<String>, note_id: &str) -> Result<()> {
        seen.push(note_id.to_string());
        if seen.len() >= RESCAN_SEEN_CHUNK {
            self.flush_seen(seen).await?;
        }
        Ok(())
    }

    async fn flush_seen(&self, seen: &mut Vec<String>) -> Result<()> {
        repository::mark_rescan_seen_batch(self.database, self.run_id, seen)
            .await
            .map_err(|e| e.with_context("focus-rescan: could not mark notes as seen"))?;
        seen.clear();
        Ok(())
    }

    /// Whether Sourcework still has an edit of this note to write to its file. A
    /// failed read counts as one: the note is then left alone.
    async fn has_pending_write(&self, note_id: &str) -> bool {
        repository::has_pending(self.database, note_id)
            .await
            .unwrap_or(true)
    }

    /// The next page of notes the walk met no file for, after `cursor`, which
    /// moves on to the page's end. Empty once there are no more.
    async fn next_missing(&self, cursor: &mut Option<String>) -> Result<Vec<NoteTimestampRecord>> {
        let page =
            repository::rescan_note_page(self.database, self.run_id, cursor.as_deref(), DB_PAGE)
                .await
                .map_err(|e| e.with_context("focus-rescan: missing-note page failed"))?;
        if let Some(last) = page.last() {
            *cursor = Some(last.id.clone());
        }
        Ok(page)
    }

    /// How many notes the sweep would delete.
    async fn count_missing(&self, now: DateTime<Utc>) -> Result<usize> {
        let mut missing = 0usize;
        let mut cursor = None;
        loop {
            let page = self.next_missing(&mut cursor).await?;
            if page.is_empty() {
                return Ok(missing);
            }
            for note in page {
                if is_past_creation_grace(&note, now) && !self.has_pending_write(&note.id).await {
                    missing += 1;
                }
            }
        }
    }

    /// Delete the notes whose files were deleted while Sourcework wasn't watching.
    async fn delete_missing(&self, now: DateTime<Utc>) -> Result<usize> {
        let notes = repository::workspace_notes(self.database);
        let mut deleted = 0usize;
        let mut cursor = None;
        loop {
            let page = self.next_missing(&mut cursor).await?;
            if page.is_empty() {
                return Ok(deleted);
            }
            for note in page {
                if !is_past_creation_grace(&note, now) || !self.file_is_gone(&note.id).await {
                    continue;
                }
                match notes.delete_from_vault_if_unqueued(&note.id).await {
                    Ok(true) => {
                        tracing::info!(id = %note.id, "focus-rescan: deleted ghost note (file gone from vault)");
                        emit_note_imported(self.app_handle, &note.id);
                        if let Some(writer) = self.vault_writer {
                            spawn_delete_workspace_note(writer);
                        }
                        deleted += 1;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!(id = %note.id, error = %e, "focus-rescan ghost DELETE failed");
                    }
                }
            }
        }
    }

    /// Looks again, since the walk may have passed before the file arrived. An
    /// id that is no file name, or a failed look, is not a file that is gone.
    async fn file_is_gone(&self, note_id: &str) -> bool {
        // repository-barrier-allow: focus rescan checks the mirrored note file before ghost deletion.
        safe_note_id(note_id)
            && !tokio::fs::try_exists(self.notes_dir.join(format!("{note_id}.md")))
                .await
                .unwrap_or(true)
    }
}

async fn is_newer_than_note(
    notes: &impl WorkspaceNotesPort,
    entry: &tokio::fs::DirEntry,
    id: &str,
) -> Result<bool> {
    let note = notes
        .get_timestamp(id)
        .await
        .map_err(|e| e.with_context("focus-rescan: timestamp lookup failed"))?;
    Ok(match note {
        None => true,
        Some(note) => is_disk_newer_than_sql(entry, &note.updated_at).await,
    })
}

/// A creation date that cannot be read is not old enough.
fn is_past_creation_grace(note: &NoteTimestampRecord, now: DateTime<Utc>) -> bool {
    parse_db_timestamp(&note.created_at)
        .is_ok_and(|created| now.signed_duration_since(created) >= CREATION_GRACE)
}

/// Strict `>` on whole-second integer timestamps. Read failures
/// conservatively return true (treat as divergent).
async fn is_disk_newer_than_sql(entry: &tokio::fs::DirEntry, sql_updated_at: &str) -> bool {
    let Ok(meta) = entry.metadata().await else {
        return true;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return true;
    };

    let Ok(sql_dt) = parse_db_timestamp(sql_updated_at) else {
        return true;
    };
    // Strict `>` so a Sourcework write (where SQL and disk land in the
    // same wall-clock second) doesn't re-import on next focus.
    // Same-second external edits are caught by the suppression registry.
    duration.as_secs() as i64 > sql_dt.timestamp()
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct RescanSummary {
    pub scanned: usize,
    pub imported: usize,
    pub deleted: usize,
}

struct RescanMembershipGuard {
    database: Database,
    run_id: String,
    active: bool,
    /// Where the release runs when the guard drops mid-scan.
    background: Arc<BackgroundTasks>,
}

impl Drop for RescanMembershipGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let database = self.database.clone();
        let run_id = self.run_id.clone();
        let _ = self.background.spawn(async move {
            let _ = crate::features::vault::repository::finish_rescan(&database, &run_id).await;
        });
    }
}

/// Fraction of the notes table the ghost-sweep may delete in one pass before
/// we treat the vault as suspect rather than edited.
///
/// Deleting half your notes between two window focuses is not a plausible
/// editing session; it is what a half-synced cloud folder looks like.
const GHOST_SWEEP_MAX_DELETE_RATIO: f64 = 0.5;

/// Below this many rows, ratio checks are meaningless — deleting 1 of 2 notes
/// is both 50% and completely ordinary.
const GHOST_SWEEP_RATIO_MIN_ROWS: usize = 4;

/// Returns `Some(reason)` when the ghost-sweep must not run.
///
/// Apart from `rescan_vault` so the policy is unit-testable without a database,
/// a Tauri handle, or a real vault on disk.
pub(super) fn ghost_sweep_block_reason(
    walk_complete: bool,
    scanned: usize,
    candidates: usize,
    total_rows: usize,
) -> Option<&'static str> {
    if candidates == 0 {
        return None; // Nothing to delete; nothing to guard against.
    }

    if !walk_complete {
        return Some("the vault directory listing did not complete");
    }

    if scanned == 0 {
        return Some("the notes directory is present but contains no files");
    }

    if total_rows >= GHOST_SWEEP_RATIO_MIN_ROWS {
        let ratio = candidates as f64 / total_rows as f64;
        if ratio >= GHOST_SWEEP_MAX_DELETE_RATIO {
            return Some("more than half the notes appear to be missing at once");
        }
    }

    None
}
