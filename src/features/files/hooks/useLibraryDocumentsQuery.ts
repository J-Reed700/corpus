import { useCallback, useMemo } from 'react';

import { useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { useClustersQuery } from '@/features/files/hooks/useClustersQuery';
import { useCustomCollectionsQuery } from '@/features/files/hooks/useCustomCollectionsQuery';
import { useFolderDocumentsQuery } from '@/features/files/hooks/useIndexedFoldersQuery';
import {
  filterLibraryDocuments,
  sortLibraryDocuments,
  useFileBrowserStore,
} from '@/features/files/stores/fileBrowserStore';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import type { CustomCollection, DocumentMetadata } from '@/types/domain/fileBrowser';

export const LIBRARY_DOCUMENTS_QUERY_KEY = ['library-documents'] as const;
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
    // Imports continue after leaving the import screen. Refresh on every visit
    // and while the library is visible so their results cannot stay hidden in
    // a fresh cache (including imports completed by background jobs).
    refetchOnMount: 'always',
    refetchInterval: 5_000,
    refetchIntervalInBackground: false,
  });
  const sortField = useFileBrowserStore(state => state.sortField);
  const sortOrder = useFileBrowserStore(state => state.sortOrder);
  const searchQuery = useFileBrowserStore(state => state.searchQuery);
  const filterByType = useFileBrowserStore(state => state.filterByType);
  const filterBySource = useFileBrowserStore(state => state.filterBySource);
  const contentSearchMatches = useFileBrowserStore(state => state.contentSearchMatches);
  const collectionsQuery = useCustomCollectionsQuery();
  const customCollections = collectionsQuery.data ?? EMPTY_CUSTOM_COLLECTIONS;
  const scope = useFileBrowserStore(state => state.scope);
  // Themes are only fetched once the rail can show them; until the cache warms
  // a theme scope matches nothing, which is one render, not a wrong answer.
  const themesQuery = useClustersQuery(scope.kind === 'theme');
  const themes = useMemo(() => themesQuery.data ?? [], [themesQuery.data]);
  const folderQuery = useFolderDocumentsQuery(scope.kind === 'folder' ? scope.path : null);
  const folderDocumentIds = folderQuery.data;

  const documents = useMemo(
    () => sortLibraryDocuments(query.data ?? [], sortField, sortOrder),
    [query.data, sortField, sortOrder]
  );
  const filteredDocuments = useMemo(
    () => filterLibraryDocuments(documents, {
      searchQuery,
      filterByType,
      filterBySource,
      contentSearchMatches,
      customCollections,
      themes,
      folderDocumentIds,
      scope,
    }),
    [
      contentSearchMatches,
      customCollections,
      documents,
      filterBySource,
      filterByType,
      folderDocumentIds,
      scope,
      searchQuery,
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
