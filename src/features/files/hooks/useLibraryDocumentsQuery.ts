import { useCallback, useDeferredValue, useMemo } from 'react';

import { useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { useLibraryContentSearch } from '@/features/files/components/FileBrowser/useLibraryContentSearch';
import { useClustersQuery } from '@/features/files/hooks/useClustersQuery';
import { useCustomCollectionsQuery } from '@/features/files/hooks/useCustomCollectionsQuery';
import { useFolderDocumentsQuery } from '@/features/files/hooks/useIndexedFoldersQuery';
import {
  filterLibraryDocuments,
  sortLibraryDocuments,
  useFileBrowserStore,
} from '@/features/files/stores/fileBrowserStore';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import { LIBRARY_DOCUMENTS_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';
import type { CustomCollection, DocumentMetadata } from '@/types/domain/fileBrowser';

export { LIBRARY_DOCUMENTS_QUERY_KEY };
const EMPTY_CUSTOM_COLLECTIONS: CustomCollection[] = [];

/** Every document in the library. */
export async function fetchLibraryDocuments(api: ApiClient = VaultAPI): Promise<DocumentMetadata[]> {
  const result = await api.listAllDocuments();
  if (!result.ok) {
    throw new Error(result.error);
  }
  return result.data;
}

export function useLibraryDocumentsQuery() {
  const api = useApi();
  const query = useQuery<DocumentMetadata[]>({
    queryKey: LIBRARY_DOCUMENTS_QUERY_KEY,
    queryFn: () => fetchLibraryDocuments(api),
    staleTime: 15_000,
    refetchOnMount: 'always',
  });
  const sortField = useFileBrowserStore(state => state.sortField);
  const sortOrder = useFileBrowserStore(state => state.sortOrder);
  const searchQuery = useFileBrowserStore(state => state.searchQuery);
  const filterByType = useFileBrowserStore(state => state.filterByType);
  const filterBySource = useFileBrowserStore(state => state.filterBySource);
  const collectionsQuery = useCustomCollectionsQuery();
  const customCollections = collectionsQuery.data ?? EMPTY_CUSTOM_COLLECTIONS;
  const scope = useFileBrowserStore(state => state.scope);
  // Themes are only fetched once the rail can show them; until the cache warms
  // a theme scope matches nothing, which is one render, not a wrong answer.
  const themesQuery = useClustersQuery(scope.kind === 'theme');
  const themes = useMemo(() => themesQuery.data ?? [], [themesQuery.data]);
  const folderQuery = useFolderDocumentsQuery(scope.kind === 'folder' ? scope.path : null);
  const folderDocumentIds = folderQuery.data;

  const deferredSortField = useDeferredValue(sortField);
  const deferredSortOrder = useDeferredValue(sortOrder);
  const deferredSearchQuery = useDeferredValue(searchQuery);
  const deferredFilterByType = useDeferredValue(filterByType);
  const deferredFilterBySource = useDeferredValue(filterBySource);

  const documents = useMemo(
    () => sortLibraryDocuments(query.data ?? [], deferredSortField, deferredSortOrder),
    [query.data, deferredSortField, deferredSortOrder]
  );
  const { contentSearchMatches } = useLibraryContentSearch(
    documents,
    scope.kind === 'corpus' ? '' : deferredSearchQuery,
    deferredFilterByType,
  );
  const filteredDocuments = useMemo(
    () => filterLibraryDocuments(documents, {
      searchQuery: deferredSearchQuery,
      filterByType: deferredFilterByType,
      filterBySource: deferredFilterBySource,
      contentSearchMatches,
      customCollections,
      themes,
      folderDocumentIds,
      scope,
    }),
    [
      contentSearchMatches,
      customCollections,
      deferredFilterBySource,
      deferredFilterByType,
      deferredSearchQuery,
      documents,
      folderDocumentIds,
      scope,
      themes,
    ]
  );

  const { refetch: refetchDocuments } = query;
  const { refetch: refetchFolderDocuments } = folderQuery;
  const refreshFiles = useCallback(async () => {
    if (scope.kind === 'folder') {
      await Promise.all([refetchDocuments(), refetchFolderDocuments()]);
      return;
    }
    await refetchDocuments();
  }, [refetchDocuments, refetchFolderDocuments, scope.kind]);

  return {
    documents,
    filteredDocuments,
    isLoading: query.isLoading || folderQuery.isLoading,
    error: query.error?.message ?? folderQuery.error?.message ?? null,
    refreshFiles,
    collections: customCollections,
    collectionsError: collectionsQuery.error?.message ?? null,
    collectionsLoading: collectionsQuery.isLoading,
    refreshCollections: collectionsQuery.refetch,
  };
}
