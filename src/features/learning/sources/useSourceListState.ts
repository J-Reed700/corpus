import { useCallback, useEffect, useMemo, useState } from 'react';

import { useSearchLearningSources } from '@/features/learning/sources/useLearningSources';
import type {
  LearningSourceLibraryItemDto,
  LearningSourceTrustEntryDto,
  LearningTrustLevel,
} from '@/lib/bindings';

export type SourceFilter = 'all' | 'updates' | 'pinned' | 'attention';

/** How many sources the Library list shows at once; the choice is kept across programs and restarts. */
export const SOURCE_PAGE_SIZES = [10, 25, 50, 100] as const;
export const SOURCE_PAGE_SIZE_KEY = 'studio.sources.pageSize';

function readPageSize(): number {
  try {
    const saved = Number(localStorage.getItem(SOURCE_PAGE_SIZE_KEY));
    return (SOURCE_PAGE_SIZES as readonly number[]).includes(saved) ? saved : SOURCE_PAGE_SIZES[0];
  } catch {
    return SOURCE_PAGE_SIZES[0];
  }
}

function writePageSize(size: number) {
  try {
    localStorage.setItem(SOURCE_PAGE_SIZE_KEY, String(size));
  } catch {
    /* The choice still holds until the panel closes. */
  }
}

export function isLegacySource(source: LearningSourceLibraryItemDto): boolean {
  return Boolean(
    source.activeVersion?.truncated ||
      source.activeVersion?.extractionVersion.toLowerCase().includes('legacy'),
  );
}

/**
 * Filter, debounced saved-text search, counts, and pagination state for the
 * course source library (purely derived pagination — zero render-time setState).
 */
export function useSourceListState({
  programId,
  sources,
  trustBySource,
}: {
  programId: string;
  sources: LearningSourceLibraryItemDto[];
  trustBySource: Map<string, LearningSourceTrustEntryDto>;
}) {
  const [filter, setFilterState] = useState<SourceFilter>('all');
  const [levelFilter, setLevelFilterState] = useState<LearningTrustLevel | 'any'>('any');
  const [query, setQuery] = useState('');
  const [searchText, setSearchText] = useState('');
  const [pageSize, setPageSize] = useState(readPageSize);
  const [rawPage, setRawPage] = useState(1);

  const setFilter = useCallback((next: SourceFilter) => {
    setFilterState(next);
    setRawPage(1);
  }, []);

  const setLevelFilter = useCallback((next: LearningTrustLevel | 'any') => {
    setLevelFilterState(next);
    setRawPage(1);
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      const trimmed = searchText.trim();
      setQuery((prev) => {
        if (prev !== trimmed) setRawPage(1);
        return trimmed;
      });
    }, 220);
    return () => window.clearTimeout(timer);
  }, [searchText]);

  const totalVersionCount = useMemo(
    () => sources.reduce((sum, source) => sum + Math.max(1, source.versions.length), 0),
    [sources],
  );

  const search = useSearchLearningSources(
    query ? { programId, query, limit: Math.max(totalVersionCount, 200) } : null,
  );

  const visibleSources = useMemo(() => {
    const haystack = query ? new Set((search.data ?? []).map((result) => result.sourceId)) : null;
    return sources.filter((source) => {
      if (filter === 'updates' && !source.pendingVersionId) return false;
      if (filter === 'pinned' && source.freshnessPolicy !== 'fixed') return false;
      if (
        filter === 'attention' &&
        source.latestCheck?.status !== 'failed' &&
        !source.pendingVersionId &&
        !isLegacySource(source)
      ) {
        return false;
      }
      if (levelFilter !== 'any' && trustBySource.get(source.id)?.trust.level !== levelFilter) return false;
      return !haystack || haystack.has(source.id);
    });
  }, [filter, levelFilter, query, search.data, sources, trustBySource]);

  const pageCount = Math.max(1, Math.ceil(visibleSources.length / pageSize));
  const page = Math.min(rawPage, pageCount);
  const pageStart = (page - 1) * pageSize;
  const pageSources = visibleSources.slice(pageStart, pageStart + pageSize);

  const goToPage = useCallback(
    (next: number) => {
      setRawPage(Math.min(Math.max(1, next), pageCount));
    },
    [pageCount],
  );

  const changePageSize = useCallback(
    (size: number) => {
      writePageSize(size);
      setPageSize(size);
      // Keep the first source on screen in view rather than jumping back to the start.
      setRawPage(Math.floor(pageStart / size) + 1);
    },
    [pageStart],
  );

  const counts = useMemo(
    () => ({
      downloaded: sources.filter((source) => Boolean(source.activeVersionId)).length,
      pinned: sources.filter((source) => source.freshnessPolicy === 'fixed').length,
      updates: sources.filter((source) => Boolean(source.pendingVersionId)).length,
      failed: sources.filter((source) => source.latestCheck?.status === 'failed').length,
      legacy: sources.filter(isLegacySource).length,
    }),
    [sources],
  );

  return {
    filter,
    setFilter,
    levelFilter,
    setLevelFilter,
    query,
    searchText,
    setSearchText,
    search,
    visibleSources,
    pageSources,
    page,
    pageCount,
    pageStart,
    pageSize,
    goToPage,
    changePageSize,
    counts,
  };
}
