import { useContext, useEffect, useMemo, useRef, useState } from 'react';

import { QueryClientContext, useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { readDocumentText } from '@/features/files/hooks/useLibraryDocumentActions';
import { useFileBrowserStore } from '@/features/files/stores/fileBrowserStore';
import { matchesTypeFilter } from '@/features/files/stores/libraryDocumentFilters';
import { queryClient as defaultQueryClient } from '@/lib/query/queryClient';
import { libraryContentSearchKey } from '@/shared/queryKeys/libraryKeys';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';
import { diagnostics } from '@/utils/diagnostics/diagnostics';

import { ContentSearchCache } from './contentSearchCache';
import { canSearchByContent, normalizeSearchToken } from './fileBrowserHelpers';

const CONTENT_SEARCH_DEBOUNCE_MS = 220;
const CONTENT_SEARCH_BATCH_SIZE = 6;
const EMPTY_MATCHES = new Set<string>();

/**
 * Searches the text of the documents in the active type facet for the search
 * query via a debounced TanStack Query, caching read text across queries.
 */
export function useLibraryContentSearch(
  documents: DocumentMetadata[],
  searchQuery: string,
  filterByType: string | null,
) {
  const api = useApi();
  const queryClient = useContext(QueryClientContext) ?? defaultQueryClient;
  const contentCacheRef = useRef(new ContentSearchCache());

  useEffect(() => {
    const currentIds = new Set(documents.map((doc) => doc.id));
    contentCacheRef.current.retain(currentIds);
  }, [documents]);

  const normalizedSearchQuery = useMemo(() => normalizeSearchToken(searchQuery), [searchQuery]);
  const activeFilter = useMemo(
    () => normalizeSearchToken(filterByType ?? '') || null,
    [filterByType],
  );

  const [debouncedQuery, setDebouncedQuery] = useState('');

  useEffect(() => {
    if (!normalizedSearchQuery) {
      setDebouncedQuery('');
      return;
    }
    const timeoutId = window.setTimeout(() => {
      setDebouncedQuery(normalizedSearchQuery);
    }, CONTENT_SEARCH_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timeoutId);
    };
  }, [normalizedSearchQuery]);

  const contentSearchScope = useMemo(
    () => documents.filter((doc) => matchesTypeFilter(doc, activeFilter)),
    [activeFilter, documents],
  );

  const documentsToCheck = useMemo(() => {
    if (!normalizedSearchQuery) return [];
    return contentSearchScope.filter((doc) => {
      const fileNameMatches = normalizeSearchToken(doc.fileName).includes(normalizedSearchQuery);
      return !fileNameMatches && canSearchByContent(doc);
    });
  }, [contentSearchScope, normalizedSearchQuery]);

  const scopeFingerprint = useMemo(
    () =>
      documentsToCheck
        .map((doc) => `${doc.id}:${doc.filePath}:${doc.modifiedAt}:${doc.indexedAt}`)
        .join('|'),
    [documentsToCheck],
  );

  const isQueryActive =
    Boolean(normalizedSearchQuery) &&
    debouncedQuery === normalizedSearchQuery &&
    documentsToCheck.length > 0;

  const searchResult = useQuery<Set<string>>(
    {
      queryKey: libraryContentSearchKey(debouncedQuery, activeFilter, scopeFingerprint),
      enabled: isQueryActive,
      retry: false,
      staleTime: 30_000,
      queryFn: async ({ signal }) => {
        const contentMatches = new Set<string>();
        try {
          for (let start = 0; start < documentsToCheck.length; start += CONTENT_SEARCH_BATCH_SIZE) {
            if (signal.aborted) {
              return EMPTY_MATCHES;
            }

            const batch = documentsToCheck.slice(start, start + CONTENT_SEARCH_BATCH_SIZE);
            const batchResults = await Promise.all(
              batch.map(async (doc) => {
                const version = JSON.stringify([doc.filePath, doc.modifiedAt, doc.indexedAt]);
                const cachedContent = contentCacheRef.current.get(doc.id, version);
                if (typeof cachedContent === 'string') {
                  return cachedContent.includes(debouncedQuery) ? doc.id : null;
                }

                const result = await readDocumentText(doc.filePath, api);
                if (!result.ok) {
                  return null;
                }

                const normalizedContent = result.data.toLowerCase();
                contentCacheRef.current.set(doc.id, version, normalizedContent);

                return normalizedContent.includes(debouncedQuery) ? doc.id : null;
              }),
            );

            for (const docId of batchResults) {
              if (docId) {
                contentMatches.add(docId);
              }
            }
          }
          return contentMatches;
        } catch (error) {
          diagnostics.capture(error, 'Library content search');
          return EMPTY_MATCHES;
        }
      },
    },
    queryClient,
  );

  const contentSearchMatches = isQueryActive ? (searchResult.data ?? EMPTY_MATCHES) : EMPTY_MATCHES;
  const isContentSearchLoading = Boolean(isQueryActive && searchResult.isFetching);

  // Compatibility bridge for FileBrowser.tsx until it reads isContentSearchLoading directly.
  useEffect(() => {
    if (useFileBrowserStore.getState().isContentSearchLoading !== isContentSearchLoading) {
      useFileBrowserStore.setState({ isContentSearchLoading });
    }
  }, [isContentSearchLoading]);

  useEffect(
    () => () => {
      if (useFileBrowserStore.getState().isContentSearchLoading) {
        useFileBrowserStore.setState({ isContentSearchLoading: false });
      }
    },
    [],
  );

  return {
    activeFilter,
    contentSearchMatches,
    isContentSearchLoading,
  };
}
