//! `CorpusSearchPort` implementation for [`ExplorerCorpusAdapter`].
//!
//! Executes two-phase search scoped to a single Explorer folder:
//! - Phase 1 (`p:`): keyset-paginated filename/path hits (zero FTS/hybrid work
//!   while filename pages fill).
//! - Phase 2 (`c:0`, `f:<offset>`, `h:<snapshot_id>:<offset>`,
//!   `hf:<snapshot_id>:<fts_offset>`): content passage hits via progressive
//!   cached hybrid search (open folder, falling through to deduplicated FTS5
//!   past `max_search_top_k`) or deterministic read-only FTS5 pagination.

use super::super::index::search::{join_relative, FolderHit, FolderSearch};
use super::search_support::{
    map_path_cursor_in, map_path_cursor_out, parse_search_cursor, path_hit, stable_bm25_score,
    InsertOutcome, SearchCursor, SnapshotIdsLookup, SnapshotLookup, INITIAL_HYBRID_WINDOW_PAGES,
    SESSION_EXPIRED_MESSAGE,
};
use super::{
    basename, normalize_relative_path, strip_offset, ExplorerCorpusAdapter,
    DEFAULT_SEARCH_PAGE_SIZE, MAX_PAGE_SIZE, PROVIDER_ID,
};
use async_trait::async_trait;
use sourcework_core::application::contracts::corpus::{
    CorpusSearchHitDto, CorpusSearchPageDto, CorpusSearchRequestDto,
};
use sourcework_core::application::ports::corpus::CorpusSearchPort;
use sourcework_core::domain::corpus::{CorpusIndexState, CorpusSearchMatchKind, CorpusSourceId};
use sourcework_core::shared::fs::language::language_for;
use sourcework_core::shared::{AppError, Result};
use sourcework_index::passage_index::chunking::lines as chunker;
use sourcework_index::passage_index::registry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

enum ContentContinuation {
    Start,
    Fts(u32),
    Hybrid { snapshot_id: u64, offset: usize },
    HybridFts { snapshot_id: u64, fts_offset: u32 },
}

/// Immutable per-request scope shared across Phase 2 search helpers.
struct SearchPageRequest<'a> {
    index_dir: &'a Path,
    full_prefix: &'a str,
    index_offset: &'a str,
    source_id: &'a CorpusSourceId,
    query: &'a str,
    path_prefix: &'a str,
    index_state: CorpusIndexState,
}

/// Mutable page accumulation state carried from Phase 1 into Phase 2.
struct PageAccumulator {
    needed: usize,
    hits: Vec<CorpusSearchHitDto>,
}

enum FilenamePhaseOutcome {
    Complete(CorpusSearchPageDto),
    Continue(Vec<CorpusSearchHitDto>),
}

fn hybrid_hit(source_id: &CorpusSourceId, hit: FolderHit) -> CorpusSearchHitDto {
    let name = basename(&hit.path);
    let language = language_for(&hit.path);
    CorpusSearchHitDto {
        source_id: source_id.clone(),
        path: hit.path,
        name,
        language,
        start_line: Some(hit.start_line),
        end_line: Some(hit.end_line),
        snippet: hit.text,
        score: hit.score,
        match_kind: CorpusSearchMatchKind::Hybrid,
    }
}

fn lexical_hit(
    source_id: &CorpusSourceId,
    path: String,
    start: usize,
    end: usize,
    text: &str,
    bm25: f64,
) -> CorpusSearchHitDto {
    let name = basename(&path);
    let language = language_for(&path);
    let start_line = u32::try_from(start).unwrap_or(u32::MAX);
    let end_line = u32::try_from(end).unwrap_or(u32::MAX);
    CorpusSearchHitDto {
        source_id: source_id.clone(),
        path,
        name,
        language,
        start_line: Some(start_line),
        end_line: Some(end_line),
        snippet: chunker::body_of(text).to_string(),
        score: stable_bm25_score(bm25),
        match_kind: CorpusSearchMatchKind::Lexical,
    }
}

impl ExplorerCorpusAdapter {
    async fn fetch_ranked_window(
        &self,
        folder_search: &FolderSearch,
        query: &str,
        path_prefix: &str,
        window: usize,
    ) -> Result<(Vec<(i64, f32)>, bool, bool)> {
        let mut raw = folder_search
            .search_ranked_ids(
                query,
                (!path_prefix.is_empty()).then_some(path_prefix),
                window.saturating_add(1),
            )
            .await?;
        let (exhausted, truncated) = if raw.len() > window {
            raw.truncate(window);
            if window >= self.max_search_top_k {
                (true, true)
            } else {
                (false, false)
            }
        } else {
            (true, false)
        };
        Ok((raw, exhausted, truncated))
    }

    async fn collect_hybrid_page(
        &self,
        folder_search: &FolderSearch,
        req: &SearchPageRequest<'_>,
        snapshot_id: u64,
        start_offset: usize,
        mut acc: PageAccumulator,
    ) -> Result<CorpusSearchPageDto> {
        let mut cursor_offset = start_offset;
        let mut collected = 0usize;
        let mut final_ranked_len = 0usize;
        let mut final_exhausted = false;
        let mut final_truncated = false;

        while collected < acc.needed {
            let remaining = acc.needed.saturating_sub(collected);
            let lookup = {
                let mut cache = self.hybrid_snapshots.lock();
                cache.lookup(
                    snapshot_id,
                    req.source_id,
                    req.query,
                    req.path_prefix,
                    cursor_offset,
                    remaining,
                    Instant::now(),
                )
            };
            match lookup {
                SnapshotLookup::Mismatch => {
                    return Err(AppError::InvalidInput(format!(
                        "Invalid search cursor: h:{snapshot_id}:{cursor_offset}"
                    )));
                }
                SnapshotLookup::Miss => {
                    return Err(AppError::InvalidInput(SESSION_EXPIRED_MESSAGE.to_string()));
                }
                SnapshotLookup::Hit {
                    slice,
                    ranked_len,
                    fetched_window,
                    exhausted,
                    truncated,
                } => {
                    final_ranked_len = ranked_len;
                    final_exhausted = exhausted;
                    final_truncated = truncated;

                    if !slice.is_empty() {
                        cursor_offset = cursor_offset.saturating_add(slice.len());
                        let hydrated = folder_search.hydrate_ranked(&slice).await?;
                        for hit in hydrated {
                            acc.hits.push(hybrid_hit(req.source_id, hit));
                            collected += 1;
                        }
                        continue;
                    }

                    if exhausted {
                        break;
                    }

                    let next_window = fetched_window
                        .saturating_mul(2)
                        .max(cursor_offset.saturating_add(remaining).saturating_add(1))
                        .min(self.max_search_top_k);
                    if next_window <= fetched_window {
                        final_exhausted = true;
                        break;
                    }
                    let (fresh_ranked, new_exhausted, new_truncated) = self
                        .fetch_ranked_window(folder_search, req.query, req.path_prefix, next_window)
                        .await?;
                    let grew = {
                        let mut cache = self.hybrid_snapshots.lock();
                        cache.grow(
                            snapshot_id,
                            req.source_id,
                            req.query,
                            req.path_prefix,
                            fresh_ranked,
                            next_window,
                            new_exhausted,
                            new_truncated,
                            Instant::now(),
                        )
                    };
                    if !grew {
                        return Err(AppError::InvalidInput(SESSION_EXPIRED_MESSAGE.to_string()));
                    }
                }
            }
        }

        if cursor_offset < final_ranked_len || !final_exhausted {
            return Ok(CorpusSearchPageDto {
                source_id: req.source_id.clone(),
                hits: acc.hits,
                next_cursor: Some(format!("h:{snapshot_id}:{cursor_offset}")),
                index_state: req.index_state,
                truncated: false,
            });
        }

        if final_truncated {
            // Reached the bounded in-memory hybrid top-K window with additional
            // matches beyond it: continue via read-only FTS5 starting from
            // offset 0, deduplicating against passage IDs already materialized
            // in the hybrid snapshot so zero lexical hits are skipped or
            // duplicated and no empty trailing page is emitted.
            let seen_ids = {
                let mut cache = self.hybrid_snapshots.lock();
                cache.seen_ids(
                    snapshot_id,
                    req.source_id,
                    req.query,
                    req.path_prefix,
                    Instant::now(),
                )
            };
            if let SnapshotIdsLookup::Hit(seen_passage_ids) = seen_ids {
                let remaining = acc.needed.saturating_sub(collected);
                return self
                    .collect_dedup_fts_page(
                        req,
                        snapshot_id,
                        0,
                        &seen_passage_ids,
                        PageAccumulator {
                            needed: remaining,
                            hits: acc.hits,
                        },
                        true,
                    )
                    .await;
            }
            return Ok(CorpusSearchPageDto {
                source_id: req.source_id.clone(),
                hits: acc.hits,
                next_cursor: None,
                index_state: req.index_state,
                truncated: true,
            });
        }

        Ok(CorpusSearchPageDto {
            source_id: req.source_id.clone(),
            hits: acc.hits,
            next_cursor: None,
            index_state: req.index_state,
            truncated: false,
        })
    }

    /// Scans read-only FTS5 starting from `start_fts_offset`, skipping any
    /// passage IDs already materialized in the hybrid snapshot (`seen_passage_ids`).
    /// Uses `(needed + 1)` lookahead so `next_cursor` (`hf:<snapshot_id>:<off>`)
    /// is emitted if and only if at least one more unseen FTS5 hit exists.
    async fn collect_dedup_fts_page(
        &self,
        req: &SearchPageRequest<'_>,
        snapshot_id: u64,
        start_fts_offset: u32,
        seen_passage_ids: &HashSet<i64>,
        mut acc: PageAccumulator,
        report_truncated_when_no_unseen_fts: bool,
    ) -> Result<CorpusSearchPageDto> {
        let mut fts_offset = start_fts_offset;
        let mut collected = 0usize;
        let mut next_unseen_offset: Option<u32> = None;
        let mut batch_size = u32::try_from(acc.needed.saturating_add(1).max(64))
            .unwrap_or(MAX_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);

        'scan: loop {
            let Some(fts_page) = registry::search_passages_fts(
                req.index_dir,
                req.full_prefix,
                req.query,
                fts_offset,
                batch_size,
            )
            .await?
            else {
                break;
            };
            let fetched_len = fts_page.hits.len();
            let has_more = fts_page.has_more;

            for (idx, hit) in fts_page.hits.into_iter().enumerate() {
                if seen_passage_ids.contains(&hit.passage.id) {
                    continue;
                }
                let Some(path) = strip_offset(req.index_offset, &hit.passage.document) else {
                    continue;
                };
                if collected < acc.needed {
                    acc.hits.push(lexical_hit(
                        req.source_id,
                        path,
                        hit.passage.start,
                        hit.passage.end,
                        &hit.passage.text,
                        hit.bm25,
                    ));
                    collected += 1;
                } else {
                    let Some(rel) = u32::try_from(idx).ok() else {
                        break 'scan;
                    };
                    next_unseen_offset = fts_offset.checked_add(rel);
                    break 'scan;
                }
            }

            if !has_more {
                break;
            }
            let Some(step) = u32::try_from(fetched_len).ok().filter(|&n| n > 0) else {
                break;
            };
            let Some(advanced) = fts_offset.checked_add(step) else {
                break;
            };
            fts_offset = advanced;
            // Everything read so far was already shown. Reading more at a time
            // keeps a page deep in the results from taking hundreds of queries.
            batch_size = batch_size.saturating_mul(2).min(MAX_PAGE_SIZE);
        }

        let next_cursor = next_unseen_offset.map(|off| format!("hf:{snapshot_id}:{off}"));
        let truncated =
            report_truncated_when_no_unseen_fts && collected == 0 && next_cursor.is_none();
        Ok(CorpusSearchPageDto {
            source_id: req.source_id.clone(),
            hits: acc.hits,
            next_cursor,
            index_state: req.index_state,
            truncated,
        })
    }

    async fn search_fts_page(
        &self,
        req: &SearchPageRequest<'_>,
        raw_offset: u32,
        mut acc: PageAccumulator,
    ) -> Result<CorpusSearchPageDto> {
        let fetch_size = u32::try_from(acc.needed)
            .unwrap_or(MAX_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let Some(fts_page) = registry::search_passages_fts(
            req.index_dir,
            req.full_prefix,
            req.query,
            raw_offset,
            fetch_size,
        )
        .await?
        else {
            return Ok(CorpusSearchPageDto {
                source_id: req.source_id.clone(),
                hits: acc.hits,
                next_cursor: None,
                index_state: req.index_state,
                truncated: false,
            });
        };

        let fetched_len = fts_page.hits.len();
        let has_more = fts_page.has_more;
        for hit in fts_page.hits {
            let Some(path) = strip_offset(req.index_offset, &hit.passage.document) else {
                continue;
            };
            acc.hits.push(lexical_hit(
                req.source_id,
                path,
                hit.passage.start,
                hit.passage.end,
                &hit.passage.text,
                hit.bm25,
            ));
        }

        let next_cursor = if has_more && fetched_len > 0 {
            let next_offset =
                raw_offset.saturating_add(u32::try_from(fetched_len).unwrap_or(fetch_size));
            Some(format!("f:{next_offset}"))
        } else {
            None
        };
        Ok(CorpusSearchPageDto {
            source_id: req.source_id.clone(),
            hits: acc.hits,
            next_cursor,
            index_state: req.index_state,
            truncated: false,
        })
    }

    async fn search_filename_phase(
        &self,
        req: &SearchPageRequest<'_>,
        page_size: u32,
        rel_cursor: Option<&str>,
    ) -> Result<FilenamePhaseOutcome> {
        let mut hits = Vec::new();
        let mapped_cursor = map_path_cursor_in(req.index_offset, rel_cursor);
        if let Some(path_page) = registry::list_documents_page(
            req.index_dir,
            req.full_prefix,
            Some(req.query),
            None,
            mapped_cursor.as_deref(),
            page_size,
        )
        .await?
        {
            hits.extend(
                path_page
                    .items
                    .into_iter()
                    .filter_map(|item| strip_offset(req.index_offset, &item.key))
                    .map(|path| path_hit(req.source_id, path)),
            );
            if path_page.next_cursor.is_some() {
                let next_cursor = map_path_cursor_out(req.index_offset, path_page.next_cursor);
                return Ok(FilenamePhaseOutcome::Complete(CorpusSearchPageDto {
                    source_id: req.source_id.clone(),
                    hits,
                    next_cursor,
                    index_state: req.index_state,
                    truncated: false,
                }));
            }
            if hits.len() >= page_size as usize {
                // Filename matches filled this page cleanly; defer
                // Phase 2 (content search) until the next page.
                return Ok(FilenamePhaseOutcome::Complete(CorpusSearchPageDto {
                    source_id: req.source_id.clone(),
                    hits,
                    next_cursor: Some("c:0".to_string()),
                    index_state: req.index_state,
                    truncated: false,
                }));
            }
        }
        Ok(FilenamePhaseOutcome::Continue(hits))
    }

    async fn continue_hybrid_snapshot(
        &self,
        root_path: &Path,
        req: &SearchPageRequest<'_>,
        snapshot_id: u64,
        offset: usize,
        acc: PageAccumulator,
    ) -> Result<CorpusSearchPageDto> {
        // Validate cursor against the cache BEFORE checking folder state
        // so expired/evicted sessions ALWAYS fail consistently regardless
        // of whether the folder is open or closed.
        let validation = {
            let mut cache = self.hybrid_snapshots.lock();
            cache.validate(
                snapshot_id,
                req.source_id,
                req.query,
                req.path_prefix,
                Instant::now(),
            )
        };
        match validation {
            SnapshotLookup::Mismatch => {
                return Err(AppError::InvalidInput(format!(
                    "Invalid search cursor: h:{snapshot_id}:{offset}"
                )));
            }
            SnapshotLookup::Miss => {
                return Err(AppError::InvalidInput(SESSION_EXPIRED_MESSAGE.to_string()));
            }
            SnapshotLookup::Hit { .. } => {}
        }
        let Some(folder_search) = self.manager.search_for(root_path).await else {
            return Err(AppError::InvalidInput(SESSION_EXPIRED_MESSAGE.to_string()));
        };
        self.collect_hybrid_page(&folder_search, req, snapshot_id, offset, acc)
            .await
    }

    async fn continue_hybrid_fts(
        &self,
        req: &SearchPageRequest<'_>,
        snapshot_id: u64,
        fts_offset: u32,
        acc: PageAccumulator,
    ) -> Result<CorpusSearchPageDto> {
        let seen_ids = {
            let mut cache = self.hybrid_snapshots.lock();
            cache.seen_ids(
                snapshot_id,
                req.source_id,
                req.query,
                req.path_prefix,
                Instant::now(),
            )
        };
        let seen_passage_ids = match seen_ids {
            SnapshotIdsLookup::Mismatch => {
                return Err(AppError::InvalidInput(format!(
                    "Invalid search cursor: hf:{snapshot_id}:{fts_offset}"
                )));
            }
            SnapshotIdsLookup::Miss => {
                return Err(AppError::InvalidInput(SESSION_EXPIRED_MESSAGE.to_string()));
            }
            SnapshotIdsLookup::Hit(ids) => ids,
        };
        self.collect_dedup_fts_page(req, snapshot_id, fts_offset, &seen_passage_ids, acc, false)
            .await
    }

    async fn start_content_search(
        &self,
        root_path: &Path,
        req: &SearchPageRequest<'_>,
        page_size: u32,
        mut acc: PageAccumulator,
    ) -> Result<CorpusSearchPageDto> {
        if let Some(folder_search) = self.manager.search_for(root_path).await {
            let initial_window = (page_size as usize)
                .saturating_mul(INITIAL_HYBRID_WINDOW_PAGES)
                .max(acc.needed.saturating_add(1))
                .min(self.max_search_top_k);
            let (ranked, exhausted, truncated) = self
                .fetch_ranked_window(&folder_search, req.query, req.path_prefix, initial_window)
                .await?;
            let outcome = self.hybrid_snapshots.lock().insert(
                req.source_id.clone(),
                req.query.to_string(),
                req.path_prefix.to_string(),
                ranked,
                initial_window,
                exhausted,
                truncated,
                Instant::now(),
            );
            match outcome {
                InsertOutcome::Cached(snapshot_id) => {
                    return self
                        .collect_hybrid_page(&folder_search, req, snapshot_id, 0, acc)
                        .await;
                }
                InsertOutcome::Oversized(ranked) => {
                    let mut consumed = 0usize;
                    let mut collected = 0usize;
                    while collected < acc.needed && consumed < ranked.len() {
                        let remaining = acc.needed.saturating_sub(collected);
                        let end = consumed.saturating_add(remaining).min(ranked.len());
                        let Some(slice) = ranked.get(consumed..end) else {
                            break;
                        };
                        if slice.is_empty() {
                            break;
                        }
                        consumed = end;
                        let hydrated = folder_search.hydrate_ranked(slice).await?;
                        for hit in hydrated {
                            acc.hits.push(hybrid_hit(req.source_id, hit));
                            collected += 1;
                        }
                    }
                    let page_truncated = truncated || consumed < ranked.len() || !exhausted;
                    return Ok(CorpusSearchPageDto {
                        source_id: req.source_id.clone(),
                        hits: acc.hits,
                        next_cursor: None,
                        index_state: req.index_state,
                        truncated: page_truncated,
                    });
                }
            }
        }

        self.search_fts_page(req, 0, acc).await
    }
}

#[async_trait]
impl CorpusSearchPort for ExplorerCorpusAdapter {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    async fn search(&self, req: &CorpusSearchRequestDto) -> Result<CorpusSearchPageDto> {
        let row = self.resolve_folder(&req.source_id).await?;
        let root_path = PathBuf::from(&row.root);
        let index_state = self.folder_index_state(&root_path).await;
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(CorpusSearchPageDto {
                source_id: req.source_id.clone(),
                hits: Vec::new(),
                next_cursor: None,
                index_state,
                truncated: false,
            });
        }

        let page_size = req
            .page_size
            .unwrap_or(DEFAULT_SEARCH_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let phase = parse_search_cursor(req.cursor.as_deref())?;
        let path_prefix = normalize_relative_path(req.path_prefix.as_deref().unwrap_or(""))?;
        let (_, index_dir, index_offset) = self.manager.resolve_index(&root_path).await;
        let full_prefix = join_relative(&index_offset, &path_prefix);
        let page_req = SearchPageRequest {
            index_dir: &index_dir,
            full_prefix: &full_prefix,
            index_offset: &index_offset,
            source_id: &req.source_id,
            query,
            path_prefix: &path_prefix,
            index_state,
        };

        // Phase 1: Filename matches first (keyset-paginated, zero FTS or
        // hybrid search while filename pages are being served). Content
        // passages are never excluded by filename matches in Phase 2.
        let (hits, continuation) = match phase {
            SearchCursor::Path(rel_cursor) => {
                match self
                    .search_filename_phase(&page_req, page_size, rel_cursor)
                    .await?
                {
                    FilenamePhaseOutcome::Complete(page) => return Ok(page),
                    FilenamePhaseOutcome::Continue(hits) => (hits, ContentContinuation::Start),
                }
            }
            SearchCursor::ContentStart => (Vec::new(), ContentContinuation::Start),
            SearchCursor::Fts(offset) => (Vec::new(), ContentContinuation::Fts(offset)),
            SearchCursor::HybridSnapshot {
                snapshot_id,
                offset,
            } => (
                Vec::new(),
                ContentContinuation::Hybrid {
                    snapshot_id,
                    offset,
                },
            ),
            SearchCursor::HybridFtsContinuation {
                snapshot_id,
                fts_offset,
            } => (
                Vec::new(),
                ContentContinuation::HybridFts {
                    snapshot_id,
                    fts_offset,
                },
            ),
        };

        let acc = PageAccumulator {
            needed: (page_size as usize).saturating_sub(hits.len()),
            hits,
        };

        // Phase 2: Content passage matches.
        match continuation {
            ContentContinuation::Fts(raw_offset) => {
                // `f:<offset>` ALWAYS continues on closed-store read-only FTS5,
                // even if the folder opened in Explorer between pages.
                self.search_fts_page(&page_req, raw_offset, acc).await
            }
            ContentContinuation::Hybrid {
                snapshot_id,
                offset,
            } => {
                self.continue_hybrid_snapshot(&root_path, &page_req, snapshot_id, offset, acc)
                    .await
            }
            ContentContinuation::HybridFts {
                snapshot_id,
                fts_offset,
            } => {
                self.continue_hybrid_fts(&page_req, snapshot_id, fts_offset, acc)
                    .await
            }
            ContentContinuation::Start => {
                self.start_content_search(&root_path, &page_req, page_size, acc)
                    .await
            }
        }
    }
}
