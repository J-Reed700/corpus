import { useState, useCallback, useEffect, useMemo, useRef, type KeyboardEvent as ReactKeyboardEvent } from 'react';

import { X } from 'lucide-react';
import { useInRouterContext, useLocation, useNavigate, useSearchParams } from 'react-router';

import { Button, PageHeader, Tabs, TabsList, TabsTrigger, TooltipProvider } from '@/components/ui';
import { useApi } from '@/contexts/ApiContext';
import { openDocumentFile, openFilePath } from '@/features/files';
import { fromSearchResult, type ResolvedReaderTarget } from '@/features/reading';
import { FilePreviewModal } from '@/features/reading/viewers';
import { scaleFusedScores } from '@/features/search/fusedScores';
import { useSearchQuery } from '@/features/search/hooks/useSearchQuery';
import { useDebounce } from '@/hooks/ui/useDebounce';
import { useMediaQuery } from '@/hooks/ui/useMediaQuery';
import { cn } from '@/lib/dom/utils';
import { getModKeyPrefix } from '@/lib/platform';
import type { SearchResult } from '@/types';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

import { SearchEmptyState } from './SearchEmptyState';
import { extractSearchFacets, filterSearchResults } from './searchFacets';
import { SearchInput } from './SearchInput';
import { SearchPreviewPane } from './SearchPreviewPane';
import { VirtualizedSearchResults } from '../VirtualList/VirtualList';

type SearchMode = 'hybrid' | 'semantic' | 'keyword';

const SEARCH_MODES: ReadonlyArray<{ id: SearchMode; label: string }> = [
  { id: 'hybrid', label: 'Hybrid' },
  { id: 'semantic', label: 'Semantic' },
  { id: 'keyword', label: 'Keyword' },
];

const WIDE_WORKBENCH_MEDIA = '(min-width: 1024px)';
const SEARCH_DEBOUNCE_MS = 60;

const EDITABLE_SELECTOR =
  'input, textarea, select, [contenteditable="true"], [contenteditable=""], [role="textbox"], [role="combobox"], [role="searchbox"]';

const OPEN_OVERLAY_SELECTOR = [
  '[role="dialog"]:not([data-state="closed"]):not([hidden])',
  '[role="alertdialog"]:not([data-state="closed"]):not([hidden])',
  '[role="menu"]:not([data-state="closed"]):not([hidden])',
  '[role="listbox"]:not([data-state="closed"]):not([hidden])',
  '[data-radix-menu-content][data-state="open"]',
  '[data-radix-popover-content][data-state="open"]',
  '[data-radix-select-content][data-state="open"]',
].join(', ');

function hasOpenInteractiveOverlay(): boolean {
  if (typeof document === 'undefined') return false;
  if (document.querySelector(OPEN_OVERLAY_SELECTOR) !== null) return true;
  const poppers = document.querySelectorAll('[data-radix-popper-content-wrapper]');
  for (const popper of poppers) {
    if (popper.hasAttribute('hidden')) continue;
    if (popper.querySelector('[role="tooltip"]') !== null) continue;
    const content = popper.firstElementChild;
    if (content?.getAttribute('data-state') === 'closed' || content?.hasAttribute('hidden')) {
      continue;
    }
    return true;
  }
  return false;
}

/**
 * SearchInterface
 *
 * Keyboard-first 2-pane discovery workbench: crisp PageHeader, search input,
 * unified pill mode Tabs, live metadata filter facets, virtualized result rows
 * with Arrow/j/k navigation, Enter/⌘Enter actions, Escape focus/clear flow,
 * and a calm desktop Quick Preview pane.
 */

export function SearchInterface() {
  const inRouter = useInRouterContext();
  return inRouter ? <SearchInterfaceWithRouter /> : <SearchInterfaceBody initialUrlQuery="" />;
}

function SearchInterfaceWithRouter() {
  const [searchParams] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  const urlQuery = searchParams.get('q') ?? '';

  const handleAskInChat = useCallback(
    (result: SearchResult) => {
      const documentId = result.documentId || result.id;
      if (!documentId) return;
      void navigate(`/chat?${new URLSearchParams({ new: '1', documentId }).toString()}`);
    },
    [navigate],
  );

  return (
    <SearchInterfaceBody
      initialUrlQuery={urlQuery}
      syncedUrlQuery={urlQuery}
      locationKey={location.key}
      onAskInChat={handleAskInChat}
    />
  );
}

interface SearchInterfaceBodyProps {
  initialUrlQuery: string;
  syncedUrlQuery?: string;
  locationKey?: string;
  onAskInChat?: (result: SearchResult) => void;
}

function SearchInterfaceBody({
  initialUrlQuery,
  syncedUrlQuery,
  locationKey,
  onAskInChat,
}: SearchInterfaceBodyProps) {
  const api = useApi();
  const isWideScreen = useMediaQuery(WIDE_WORKBENCH_MEDIA);
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState(initialUrlQuery);
  const lastSyncRef = useRef({ syncedUrlQuery, locationKey });

  useEffect(() => {
    const prev = lastSyncRef.current;
    if (prev.syncedUrlQuery === syncedUrlQuery && prev.locationKey === locationKey) {
      return;
    }
    lastSyncRef.current = { syncedUrlQuery, locationKey };
    if (syncedUrlQuery !== undefined && (syncedUrlQuery !== '' || prev.syncedUrlQuery)) {
      setQuery(syncedUrlQuery);
    }
  }, [syncedUrlQuery, locationKey]);

  const [searchMode, setSearchMode] = useState<SearchMode>('hybrid');
  const [pageCount, setPageCount] = useState(1);
  const [activeType, setActiveType] = useState<string | null>(null);
  const [activeSource, setActiveSource] = useState<string | null>(null);
  const [selectedResultId, setSelectedResultId] = useState<string | null>(null);
  const [scrollSignal, setScrollSignal] = useState(0);
  const [previewTarget, setPreviewTarget] = useState<ResolvedReaderTarget | null>(null);
  const [openError, setOpenError] = useState<string | null>(null);

  const debouncedQuery = useDebounce(query, SEARCH_DEBOUNCE_MS);

  useEffect(() => {
    setPageCount(1);
  }, [debouncedQuery, searchMode]);

  const searchQueryResult = useSearchQuery({
    query: debouncedQuery,
    mode: searchMode,
    pageCount,
  });
  const {
    data: results = [],
    isLoading: isSearching,
    isFetching,
    error,
    refetch,
  } = searchQueryResult;
  const baseLimit = searchQueryResult.baseLimit ?? 20;
  const effectiveLimit = searchQueryResult.effectiveLimit ?? baseLimit * pageCount;
  const canLoadMore =
    results.length >= effectiveLimit ||
    (isFetching && pageCount > 1 && results.length >= baseLimit * (pageCount - 1));

  const hasSearched = debouncedQuery.trim().length > 0;

  const groupedResults = useMemo<SearchResult[]>(() => {
    if (results.length === 0) {
      return [];
    }

    const mergeMaxScore = (
      current: number | null | undefined,
      incoming: number | null | undefined
    ): number | null => {
      if (current == null && incoming == null) {
        return null;
      }
      return Math.max(current ?? Number.NEGATIVE_INFINITY, incoming ?? Number.NEGATIVE_INFINITY);
    };

    const mergeMinRank = (
      current: number | null | undefined,
      incoming: number | null | undefined
    ): number | null => {
      if (current == null && incoming == null) {
        return null;
      }
      return Math.min(current ?? Number.MAX_SAFE_INTEGER, incoming ?? Number.MAX_SAFE_INTEGER);
    };

    const grouped = new Map<string, SearchResult>();

    for (const rawResult of results) {
      const key = rawResult.documentId || rawResult.id;
      const rawChunkId = rawResult.chunkId || rawResult.id;
      const excerpt = rawResult.content?.trim();
      const existing = grouped.get(key);

      if (!existing) {
        grouped.set(key, {
          ...rawResult,
          id: key,
          chunkId: rawChunkId,
          documentId: rawResult.documentId || key,
          highlights: excerpt ? [excerpt] : [],
        });
        continue;
      }

      const isHigherRanked = rawResult.score > existing.score;
      const hasRawMetadata = Object.keys(rawResult.metadata || {}).length > 0;
      const hasExistingMetadata = Object.keys(existing.metadata || {}).length > 0;
      if (isHigherRanked) {
        existing.score = rawResult.score;
        existing.chunkId = rawChunkId;
        existing.content = rawResult.content;
        existing.position = rawResult.position ?? existing.position;
        existing.path = rawResult.path ?? existing.path;
        existing.title = rawResult.title || existing.title;
        if (hasRawMetadata) {
          existing.metadata = rawResult.metadata;
        }
      } else {
        existing.path = existing.path ?? rawResult.path;
        existing.title = existing.title || rawResult.title;
        if (!hasExistingMetadata && hasRawMetadata) {
          existing.metadata = rawResult.metadata;
        }
      }

      existing.vectorScore = mergeMaxScore(existing.vectorScore, rawResult.vectorScore);
      existing.bm25Score = mergeMaxScore(existing.bm25Score, rawResult.bm25Score);
      existing.vectorRank = mergeMinRank(existing.vectorRank, rawResult.vectorRank);
      existing.bm25Rank = mergeMinRank(existing.bm25Rank, rawResult.bm25Rank);

      if (excerpt) {
        const currentHighlights = existing.highlights || [];
        if (!currentHighlights.includes(excerpt)) {
          existing.highlights = [...currentHighlights, excerpt];
        }
      }
    }

    const deduplicated = Array.from(grouped.values())
      .map((result) => ({
        ...result,
        highlights: result.highlights || [],
      }))
      .sort((a, b) => b.score - a.score);

    return scaleFusedScores(deduplicated);
  }, [results]);

  const facets = useMemo(() => extractSearchFacets(groupedResults), [groupedResults]);

  // Clear stale filters when the underlying result set changes.
  useEffect(() => {
    if (activeType && !facets.types.some((item) => item.value === activeType)) {
      setActiveType(null);
    }
    if (activeSource && !facets.sources.some((item) => item.value === activeSource)) {
      setActiveSource(null);
    }
  }, [facets, activeType, activeSource]);

  const filteredResults = useMemo(
    () => filterSearchResults(groupedResults, activeType, activeSource),
    [groupedResults, activeType, activeSource],
  );

  const hasActiveFilters = Boolean(activeType || activeSource);
  const showFacetBar =
    groupedResults.length > 0 &&
    (facets.types.length > 1 || facets.sources.length > 1 || hasActiveFilters);

  const activeIndex = useMemo(() => {
    if (filteredResults.length === 0) return -1;
    if (selectedResultId) {
      const idx = filteredResults.findIndex((item) => item.id === selectedResultId);
      if (idx >= 0) return idx;
    }
    return 0;
  }, [filteredResults, selectedResultId]);

  const selectedResult = activeIndex >= 0 ? filteredResults[activeIndex] ?? null : null;
  const showTwoPane = isWideScreen && filteredResults.length > 0 && selectedResult !== null;

  const moveSelection = useCallback(
    (delta: 1 | -1) => {
      if (filteredResults.length === 0) return;
      const explicitIndex = selectedResultId
        ? filteredResults.findIndex((item) => item.id === selectedResultId)
        : -1;
      const current = explicitIndex >= 0 ? explicitIndex : showTwoPane ? 0 : -1;
      let nextIndex: number;
      if (current < 0) {
        nextIndex = delta > 0 ? 0 : filteredResults.length - 1;
      } else {
        nextIndex = Math.max(0, Math.min(filteredResults.length - 1, current + delta));
      }
      const next = filteredResults[nextIndex];
      if (next) {
        setSelectedResultId(next.id);
        setScrollSignal((n) => n + 1);
      }
    },
    [filteredResults, selectedResultId, showTwoPane],
  );

  const handleQueryChange = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      setQuery(e.target.value);
    },
    []
  );

  const handleClearQuery = useCallback(() => {
    setQuery('');
    setActiveType(null);
    setActiveSource(null);
    setSelectedResultId(null);
  }, []);

  const handleResultSelect = useCallback((result: SearchResult) => {
    setSelectedResultId(result.id);
  }, []);

  const handleResultOpen = useCallback(async (result: SearchResult) => {
    setOpenError(null);

    const target = fromSearchResult(result);
    if (!target.source.documentId && !target.source.filePath) {
      setOpenError('Result has no document identifier');
      return;
    }

    if (/^https?:\/\//i.test(target.source.filePath)) {
      setPreviewTarget(target);
      return;
    }

    const targetId = result.documentId || result.id || target.source.documentId;
    if (targetId) {
      const byId = await openDocumentFile(targetId, api);
      if (byId.ok) {
        if (byId.data.action === 'render_internal') {
          setPreviewTarget(target);
        }
        return;
      }

      if (typeof result.path === 'string' && result.path.length > 0) {
        const byPath = await openFilePath(result.path, api);
        if (byPath.ok) {
          if (byPath.data.action === 'render_internal') {
            setPreviewTarget(target);
          }
          return;
        }

        setOpenError(byPath.error || byId.error || "Couldn't open result");
        return;
      }

      setOpenError(byId.error || "Couldn't open result");
      return;
    }

    setOpenError('Result has no document identifier');
  }, [api]);

  const handleInputKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLInputElement>) => {
      if (event.defaultPrevented) return;
      if (event.key === 'ArrowDown') {
        if (filteredResults.length === 0) return;
        event.preventDefault();
        moveSelection(1);
        return;
      }
      if (event.key === 'ArrowUp') {
        if (filteredResults.length === 0) return;
        event.preventDefault();
        moveSelection(-1);
        return;
      }
      if (event.key === 'Enter' && selectedResult) {
        if (event.metaKey || event.ctrlKey) {
          if (onAskInChat) {
            event.preventDefault();
            onAskInChat(selectedResult);
          }
          return;
        }
        if (!event.shiftKey && !event.altKey) {
          event.preventDefault();
          void handleResultOpen(selectedResult);
        }
        return;
      }
      if (event.key === 'Escape') {
        if (query.length > 0) {
          event.preventDefault();
          handleClearQuery();
        } else if (hasActiveFilters) {
          event.preventDefault();
          setActiveType(null);
          setActiveSource(null);
        }
      }
    },
    [
      filteredResults.length,
      handleClearQuery,
      handleResultOpen,
      hasActiveFilters,
      moveSelection,
      onAskInChat,
      query.length,
      selectedResult,
    ],
  );

  // Surface-level keyboard navigation (j/k, ↑/↓, ↵, ⌘↵, Esc) when focus is
  // outside the search input (e.g. browsing results or inspecting preview).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || previewTarget !== null) return;
      if (hasOpenInteractiveOverlay()) return;

      const target = event.target instanceof Element ? event.target : null;
      const inSearchInput = target === inputRef.current;
      if (inSearchInput) return;

      const inEditable = target !== null && target.closest(EDITABLE_SELECTOR) !== null;
      if (inEditable) return;

      if (!event.metaKey && !event.ctrlKey && !event.altKey) {
        if (event.key === 'ArrowDown' || event.key === 'j') {
          if (filteredResults.length === 0) return;
          event.preventDefault();
          moveSelection(1);
          return;
        }
        if (event.key === 'ArrowUp' || event.key === 'k') {
          if (filteredResults.length === 0) return;
          event.preventDefault();
          moveSelection(-1);
          return;
        }
      }

      if (event.key === 'Enter' && selectedResult) {
        if (event.metaKey || event.ctrlKey) {
          if (onAskInChat) {
            event.preventDefault();
            onAskInChat(selectedResult);
          }
          return;
        }
        // Leave Enter on explicit buttons/links/tabs to those interactive controls.
        const onInteractiveControl =
          target !== null && target.closest('button, a, [role="tab"]') !== null;
        if (!onInteractiveControl && !event.shiftKey && !event.altKey) {
          event.preventDefault();
          void handleResultOpen(selectedResult);
        }
        return;
      }

      if (event.key === 'Escape') {
        const hasSearchStateToManage =
          query.length > 0 || hasActiveFilters || selectedResultId !== null;
        if (!hasSearchStateToManage) return;
        event.preventDefault();
        inputRef.current?.focus();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    filteredResults.length,
    handleResultOpen,
    hasActiveFilters,
    moveSelection,
    onAskInChat,
    previewTarget,
    query.length,
    selectedResult,
    selectedResultId,
  ]);

  const resultMetaLabel = useMemo(() => {
    if (groupedResults.length === 0) return undefined;
    if (hasActiveFilters) {
      return `${filteredResults.length} of ${groupedResults.length} results`;
    }
    return `${groupedResults.length} ${groupedResults.length === 1 ? 'result' : 'results'}`;
  }, [filteredResults.length, groupedResults.length, hasActiveFilters]);

  const modPrefix = getModKeyPrefix();
  const visibleSelectedId =
    showTwoPane || selectedResultId !== null ? selectedResult?.id ?? null : null;

  return (
    <TooltipProvider>
      <main className="h-full overflow-y-auto bg-bg">
        <div className="mx-auto w-full max-w-[1100px] px-8 pt-8 pb-16">
          <PageHeader title="Search" meta={resultMetaLabel} />

          <div>
            <SearchInput
              inputRef={inputRef}
              value={query}
              onChange={handleQueryChange}
              onClear={handleClearQuery}
              onKeyDown={handleInputKeyDown}
              isSearching={isSearching}
            />

            <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
              <Tabs
                variant="pill"
                value={searchMode}
                onValueChange={(value) => setSearchMode(value as SearchMode)}
              >
                <TabsList aria-label="Search mode">
                  {SEARCH_MODES.map((mode) => (
                    <TabsTrigger
                      key={mode.id}
                      value={mode.id}
                      onClick={() => setSearchMode(mode.id)}
                    >
                      {mode.label}
                    </TabsTrigger>
                  ))}
                </TabsList>
              </Tabs>

              {filteredResults.length > 0 && (
                <div
                  className="hidden items-center gap-3 text-xxs text-text-muted sm:flex"
                  aria-hidden="true"
                >
                  <span className="inline-flex items-center gap-1">
                    <kbd className="kbd">↑↓</kbd>
                    <span>/</span>
                    <kbd className="kbd">j</kbd>
                    <kbd className="kbd">k</kbd>
                    <span>Navigate</span>
                  </span>
                  <span className="inline-flex items-center gap-1">
                    <kbd className="kbd">↵</kbd>
                    <span>Open</span>
                  </span>
                  {onAskInChat && (
                    <span className="inline-flex items-center gap-1">
                      <kbd className="kbd">{modPrefix}↵</kbd>
                      <span>Ask</span>
                    </span>
                  )}
                  <span className="inline-flex items-center gap-1">
                    <kbd className="kbd">Esc</kbd>
                    <span>Clear</span>
                  </span>
                </div>
              )}
            </div>

            {showFacetBar && (
              <div
                className="mt-3.5 flex flex-wrap items-center gap-1.5"
                role="group"
                aria-label="Filter search results"
              >
                {facets.types.length > 1 &&
                  facets.types.map((facet) => {
                    const active = activeType === facet.value;
                    return (
                      <button
                        key={`type-${facet.value}`}
                        type="button"
                        aria-pressed={active}
                        onClick={() => setActiveType(active ? null : facet.value)}
                        className={cn(
                          'inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-xs transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                          active
                            ? 'border-accent/35 bg-accent-muted font-medium text-accent'
                            : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                        )}
                      >
                        <span>{facet.value}</span>
                        <span
                          className={cn(
                            'tabular-nums text-xxs',
                            active ? 'text-accent/80' : 'text-text-muted',
                          )}
                        >
                          {facet.count}
                        </span>
                      </button>
                    );
                  })}

                {facets.types.length > 1 && facets.sources.length > 1 && (
                  <span aria-hidden="true" className="mx-1 h-4 w-px bg-border-subtle" />
                )}

                {facets.sources.length > 1 &&
                  facets.sources.map((facet) => {
                    const active = activeSource === facet.value;
                    return (
                      <button
                        key={`source-${facet.value}`}
                        type="button"
                        aria-pressed={active}
                        onClick={() => setActiveSource(active ? null : facet.value)}
                        className={cn(
                          'inline-flex h-7 max-w-[200px] items-center gap-1.5 rounded-full border px-2.5 text-xs transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                          active
                            ? 'border-accent/35 bg-accent-muted font-medium text-accent'
                            : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                        )}
                      >
                        <span className="truncate">{facet.value}</span>
                        <span
                          className={cn(
                            'shrink-0 tabular-nums text-xxs',
                            active ? 'text-accent/80' : 'text-text-muted',
                          )}
                        >
                          {facet.count}
                        </span>
                      </button>
                    );
                  })}

                {hasActiveFilters && (
                  <button
                    type="button"
                    onClick={() => {
                      setActiveType(null);
                      setActiveSource(null);
                    }}
                    className="ml-1 inline-flex h-7 items-center gap-1 rounded-full px-2 text-xs text-text-tertiary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <X className="h-3 w-3" strokeWidth={1.75} aria-hidden="true" />
                    Clear
                  </button>
                )}
              </div>
            )}
          </div>

          {error && (
            <p className="mt-4 text-sm text-danger-fg">
              <span>Couldn&apos;t search. {error.message}</span>{' '}
              <button
                type="button"
                onClick={() => void refetch()}
                disabled={isFetching}
                className="font-medium underline underline-offset-2 disabled:opacity-60"
              >
                Try again
              </button>
            </p>
          )}
          {openError && <p className="mt-4 text-sm text-danger-fg">{openError}</p>}

          <div className="mt-6">
            {groupedResults.length === 0 ? (
              // A failed search found nothing because it never looked; saying
              // "no results" beside the failure would read as an empty search.
              error ? null : (
                <SearchEmptyState
                  hasSearched={hasSearched}
                  query={debouncedQuery}
                  isSearching={isSearching}
                  onPickRecent={setQuery}
                />
              )
            ) : filteredResults.length === 0 ? (
              <div className="flex items-center justify-between gap-4 rounded-xl border border-border-subtle bg-surface px-5 py-4">
                <div>
                  <p className="font-sans text-sm font-semibold tracking-[-0.01em] text-text-primary">
                    No results match the selected filters.
                  </p>
                  <p className="mt-0.5 text-xs text-text-secondary">
                    Reset filters to view all {groupedResults.length} matches.
                  </p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    setActiveType(null);
                    setActiveSource(null);
                  }}
                >
                  Reset filters
                </Button>
              </div>
            ) : (
              <div
                className={cn(
                  showTwoPane && 'grid grid-cols-[minmax(0,1fr)_360px] items-start gap-7',
                )}
              >
                <div className="min-w-0">
                  <VirtualizedSearchResults
                    results={filteredResults}
                    query={debouncedQuery}
                    selectedId={visibleSelectedId}
                    activeIndex={visibleSelectedId ? activeIndex : -1}
                    scrollSignal={scrollSignal}
                    showQuickPreviewAction={showTwoPane}
                    onResultSelect={handleResultSelect}
                    onResultOpen={handleAsyncEvent(handleResultOpen)}
                  />
                  {canLoadMore && (
                    <div className="mt-4 flex justify-center">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={isFetching}
                        onClick={() => setPageCount((prev) => prev + 1)}
                      >
                        {isFetching ? 'Loading…' : 'Load more results'}
                      </Button>
                    </div>
                  )}
                </div>

                {showTwoPane && selectedResult && (
                  <SearchPreviewPane
                    result={selectedResult}
                    query={debouncedQuery}
                    onOpen={handleAsyncEvent(handleResultOpen)}
                    onAskInChat={onAskInChat}
                  />
                )}
              </div>
            )}
          </div>
        </div>

        <FilePreviewModal
          isOpen={previewTarget !== null}
          onClose={() => setPreviewTarget(null)}
          source={previewTarget?.source ?? null}
          initialLocator={previewTarget?.locator ?? null}
        />
      </main>
    </TooltipProvider>
  );
}

SearchInterface.displayName = 'SearchInterface';
