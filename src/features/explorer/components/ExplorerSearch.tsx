import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { Filter, Search, X } from 'lucide-react';

import { useExplorerSearchQuery } from '@/features/explorer/api/queries';
import { useExplorerStore } from '@/features/explorer/stores/explorerStore';
import { cn } from '@/lib/dom/utils';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

import { commonIncludePrefix, matchesGlobFilters } from '../model/globMatch';

const MIN_QUERY = 2;
const DEBOUNCE_MS = 250;
const INITIAL_MAX_RESULTS = 200;
const MAX_RESULTS_STEP = 500;
const MATCH_ROW_HEIGHT = 44;
const INITIAL_SEARCH_RECT = { width: 260, height: 600 };
const OBSERVE_SEARCH_RECT = createObserveElementRect(INITIAL_SEARCH_RECT);

interface GlobChip {
  id: string;
  kind: 'include' | 'exclude';
  pattern: string;
}

function escapeRegExp(literal: string): string {
  return literal.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function buildPreviewMatcher(
  query: string,
  caseSensitive: boolean,
  wholeWord: boolean,
  useRegex: boolean,
): ((preview: string) => boolean) | null {
  if (!query) return null;
  if (!caseSensitive && !wholeWord && !useRegex) return null;
  try {
    const body = useRegex ? query : escapeRegExp(query);
    const wrapped = wholeWord ? `\\b(?:${body})\\b` : body;
    const flags = caseSensitive ? '' : 'i';
    const re = new RegExp(wrapped, flags);
    return (preview: string) => re.test(preview);
  } catch {
    return null;
  }
}

/**
 * Power search across the folder's text:
 * - Inline `Aa` (case), `\b` (whole word), and `.*` (regex) toggles
 * - Include/exclude glob filter chips (`src/**`, `!*.test.ts`)
 * - `ArrowDown` / `ArrowUp` / `Enter` result stepping over the virtualized list
 */
export function ExplorerSearch({ root, onActiveChange }: { root: string; onActiveChange: (_active: boolean) => void }) {
  const reveal = useExplorerStore((state) => state.reveal);
  const [input, setInput] = useState('');
  const [query, setQuery] = useState('');
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [wholeWord, setWholeWord] = useState(false);
  const [useRegex, setUseRegex] = useState(false);
  const [showFilters, setShowFilters] = useState(false);
  const [globInput, setGlobInput] = useState('');
  const [chips, setChips] = useState<GlobChip[]>([]);
  const [activeIndex, setActiveIndex] = useState(-1);

  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(input.trim()), DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [input]);

  const includeGlobs = useMemo(
    () => chips.filter((chip) => chip.kind === 'include').map((chip) => chip.pattern),
    [chips],
  );
  const excludeGlobs = useMemo(
    () => chips.filter((chip) => chip.kind === 'exclude').map((chip) => chip.pattern),
    [chips],
  );
  const pathPrefix = useMemo(() => commonIncludePrefix(includeGlobs), [includeGlobs]);

  const effectiveBackendQuery = useMemo(() => {
    if (!query) return '';
    if (wholeWord && !useRegex) return `\\b${escapeRegExp(query)}\\b`;
    return query;
  }, [query, useRegex, wholeWord]);
  const backendRegex = useRegex || wholeWord;

  const searchScope = `${root}\0${effectiveBackendQuery}\0${backendRegex}\0${pathPrefix ?? ''}`;
  const [limitState, setLimitState] = useState<{ scope: string; maxResults: number }>({
    scope: searchScope,
    maxResults: INITIAL_MAX_RESULTS,
  });
  const maxResults = limitState.scope === searchScope ? limitState.maxResults : INITIAL_MAX_RESULTS;

  const active = query.length >= MIN_QUERY;
  useEffect(() => onActiveChange(active), [active, onActiveChange]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const results = useExplorerSearchQuery(
    root,
    effectiveBackendQuery,
    active,
    maxResults,
    backendRegex || pathPrefix ? { regex: backendRegex, pathPrefix } : undefined,
  );

  const previewMatcher = useMemo(
    () => buildPreviewMatcher(query, caseSensitive, wholeWord, useRegex),
    [caseSensitive, query, useRegex, wholeWord],
  );

  const matches = useMemo(() => {
    const raw = results.data?.matches ?? [];
    if (!previewMatcher && includeGlobs.length === 0 && excludeGlobs.length === 0) return raw;
    return raw.filter((match) => {
      if (!matchesGlobFilters(match.path, includeGlobs, excludeGlobs)) return false;
      if (previewMatcher && !previewMatcher(match.preview)) return false;
      return true;
    });
  }, [excludeGlobs, includeGlobs, previewMatcher, results.data?.matches]);

  // Reset active highlight when match set changes.
  useEffect(() => {
    setActiveIndex(-1);
  }, [matches.length, query, caseSensitive, wholeWord, useRegex, chips]);

  const virtualizer = useVirtualizer({
    count: matches.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => MATCH_ROW_HEIGHT,
    getItemKey: (index) => {
      const match = matches[index];
      return match ? `${match.path}:${match.line}:${match.column}` : index;
    },
    observeElementRect: OBSERVE_SEARCH_RECT,
    initialRect: INITIAL_SEARCH_RECT,
    overscan: 10,
    useAnimationFrameWithResizeObserver: true,
  });

  const addGlobChip = (raw: string) => {
    const trimmed = raw.trim();
    if (!trimmed) return;
    const isExclude = trimmed.startsWith('!');
    const pattern = isExclude ? trimmed.slice(1).trim() : trimmed;
    if (!pattern) return;
    const kind: GlobChip['kind'] = isExclude ? 'exclude' : 'include';
    const id = `${kind}:${pattern}`;
    setChips((prev) => (prev.some((chip) => chip.id === id) ? prev : [...prev, { id, kind, pattern }]));
    setGlobInput('');
  };

  const handleSearchKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Escape') {
      setInput('');
      setActiveIndex(-1);
      return;
    }
    if (!active || matches.length === 0) return;

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = activeIndex < 0 ? 0 : Math.min(matches.length - 1, activeIndex + 1);
      setActiveIndex(next);
      virtualizer.scrollToIndex(next, { align: 'auto' });
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const next = activeIndex <= 0 ? matches.length - 1 : activeIndex - 1;
      setActiveIndex(next);
      virtualizer.scrollToIndex(next, { align: 'auto' });
    } else if (event.key === 'Enter') {
      const targetIndex = activeIndex >= 0 ? activeIndex : 0;
      const target = matches[targetIndex];
      if (target) {
        event.preventDefault();
        reveal(target.path, { startLine: target.line, endLine: target.line });
      }
    }
  };

  const toggleClass = (pressed: boolean) =>
    cn(
      'inline-flex h-5 min-w-5 items-center justify-center rounded-xs px-1 font-mono text-[10.5px] font-medium transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring',
      pressed
        ? 'bg-accent-muted text-accent'
        : 'text-text-muted hover:bg-[hsl(var(--text-primary)/0.07)] hover:text-text-primary',
    );

  const activeDescendant = activeIndex >= 0 && activeIndex < matches.length ? `explorer-search-match-${activeIndex}` : undefined;

  return (
    <>
      <div className="flex shrink-0 flex-col border-b border-border-subtle px-2 py-1.5 gap-1">
        <div className="relative flex h-[26px] items-center">
          <Search
            className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-text-muted"
            strokeWidth={1.75}
            aria-hidden="true"
          />
          <input
            type="search"
            value={input}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={handleSearchKeyDown}
            placeholder="Search"
            aria-label="Search in folder"
            aria-activedescendant={activeDescendant}
            className="h-full w-full rounded-md bg-[hsl(var(--text-primary)/0.04)] pl-7 pr-6 text-ui text-text-primary placeholder:text-text-muted focus:outline-hidden focus-visible:ring-1 focus-visible:ring-ring [&::-webkit-search-cancel-button]:hidden"
          />
          {input && (
            <button
              type="button"
              aria-label="Clear search"
              onClick={() => setInput('')}
              className="absolute right-1 top-1/2 inline-flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded-sm text-text-tertiary hover:text-text-primary"
            >
              <X className="h-3 w-3" strokeWidth={2} />
            </button>
          )}
        </div>

        <div className="flex items-center justify-between gap-1">
          <div className="flex items-center gap-0.5" role="group" aria-label="Search options">
            <button
              type="button"
              aria-pressed={caseSensitive}
              aria-label="Match case"
              title="Match case (Aa)"
              onClick={() => setCaseSensitive((v) => !v)}
              className={toggleClass(caseSensitive)}
            >
              Aa
            </button>
            <button
              type="button"
              aria-pressed={wholeWord}
              aria-label="Match whole word"
              title="Match whole word (\b)"
              onClick={() => setWholeWord((v) => !v)}
              className={toggleClass(wholeWord)}
            >
              \b
            </button>
            <button
              type="button"
              aria-pressed={useRegex}
              aria-label="Use regular expression"
              title="Use regular expression (.*)"
              onClick={() => setUseRegex((v) => !v)}
              className={toggleClass(useRegex)}
            >
              .*
            </button>
          </div>

          <button
            type="button"
            aria-pressed={showFilters || chips.length > 0}
            aria-label="Filter files by path glob"
            title="Include or exclude path globs (e.g. src/**, !*.test.ts)"
            onClick={() => setShowFilters((v) => !v)}
            className={cn(toggleClass(showFilters || chips.length > 0), 'gap-1 px-1.5 font-sans text-xxs')}
          >
            <Filter className="h-3 w-3" strokeWidth={1.75} aria-hidden="true" />
            {chips.length > 0 && <span className="tabular-nums">{chips.length}</span>}
          </button>
        </div>

        {(showFilters || chips.length > 0) && (
          <div className="flex flex-col gap-1 pt-0.5">
            {showFilters && (
              <input
                type="text"
                value={globInput}
                onChange={(event) => setGlobInput(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    event.preventDefault();
                    addGlobChip(globInput);
                  } else if (event.key === 'Escape') {
                    setShowFilters(false);
                  }
                }}
                placeholder="Glob: src/** or !*.test.ts (Enter)"
                aria-label="Path glob filter"
                className="h-6 w-full rounded-sm border border-border-subtle bg-surface px-2 font-mono text-xxs text-text-primary placeholder:text-text-muted focus:border-ring focus:outline-hidden"
              />
            )}
            {chips.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {chips.map((chip) => (
                  <span
                    key={chip.id}
                    className={cn(
                      'inline-flex max-w-full items-center gap-1 rounded-sm px-1.5 py-0.5 font-mono text-[10.5px]',
                      chip.kind === 'exclude'
                        ? 'bg-danger-muted text-danger-fg'
                        : 'bg-accent-muted text-accent',
                    )}
                  >
                    <span className="truncate">
                      {chip.kind === 'exclude' ? `!${chip.pattern}` : chip.pattern}
                    </span>
                    <button
                      type="button"
                      aria-label={`Remove filter ${chip.kind === 'exclude' ? '!' : ''}${chip.pattern}`}
                      onClick={() => setChips((prev) => prev.filter((item) => item.id !== chip.id))}
                      className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-xs hover:bg-[hsl(var(--text-primary)/0.1)]"
                    >
                      <X className="h-2.5 w-2.5" aria-hidden="true" />
                    </button>
                  </span>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {active && (
        <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto py-1" aria-label="Search results">
          {results.isPending ? (
            <p className="px-4 py-2 text-xs text-text-muted">Searching…</p>
          ) : results.isError ? (
            <p role="alert" className="px-4 py-2 text-xs text-danger-fg">
              {results.error.message}
            </p>
          ) : matches.length === 0 ? (
            <p className="px-4 py-2 text-xs text-text-muted">
              No matches in {results.data.filesScanned.toLocaleString()} files.
            </p>
          ) : (
            <>
              <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
                {virtualizer.getVirtualItems().map((virtualRow) => {
                  const match = matches[virtualRow.index]!;
                  const isActive = virtualRow.index === activeIndex;
                  return (
                    <button
                      id={`explorer-search-match-${virtualRow.index}`}
                      key={`${match.path}:${match.line}:${match.column}`}
                      type="button"
                      aria-current={isActive ? 'true' : undefined}
                      onMouseEnter={() => setActiveIndex(virtualRow.index)}
                      onClick={() => reveal(match.path, { startLine: match.line, endLine: match.line })}
                      className={cn(
                        'row-hover absolute left-0 right-0 top-0 flex w-full flex-col px-3 py-1 text-left',
                        isActive && 'bg-accent-muted/70',
                      )}
                      style={{
                        height: MATCH_ROW_HEIGHT,
                        transform: `translateY(${virtualRow.start}px)`,
                      }}
                    >
                      <span className="truncate text-xs text-text-muted">
                        {match.path}:{match.line}
                      </span>
                      <span className="truncate font-mono text-xs text-text-primary">{match.preview.trim()}</span>
                    </button>
                  );
                })}
              </div>
              {results.data.truncated && (
                <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xxs text-text-muted">
                  <span>More matches than shown. Narrow the search.</span>
                  <button
                    type="button"
                    disabled={results.isFetching}
                    onClick={() => setLimitState({ scope: searchScope, maxResults: maxResults + MAX_RESULTS_STEP })}
                    className="font-medium text-text-secondary transition-colors hover:text-text-primary disabled:opacity-50"
                  >
                    {results.isFetching ? 'Loading…' : 'Show more matches'}
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      )}
    </>
  );
}
