import { skipToken, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  INDEXED_FOLDERS_QUERY_KEY,
  SETTINGS_QUERY_KEY,
} from '@/lib/query/queryClient';
import { corpusKeys } from '@/shared/queryKeys/corpusKeys';
import type { IndexedFolder } from '@/types/api/files';

export { INDEXED_FOLDERS_QUERY_KEY };

export function useIndexedFoldersQuery() {
  const api = useApi();
  return useQuery<IndexedFolder[]>({
    queryKey: INDEXED_FOLDERS_QUERY_KEY,
    queryFn: async () => {
      const result = await api.getIndexedFolders();
      if (!result.ok) {
        throw new Error(result.error);
      }
      return result.data;
    },
    staleTime: 30_000,
  });
}

/**
 * The documents that files in a watched folder became, or nothing to ask for
 * when `path` is null. The library keeps its own copy of each file, so a
 * document's path does not say which folder it came from. Keyed under the
 * folder list, so whatever refreshes that refreshes this.
 */
export function useFolderDocumentsQuery(path: string | null) {
  const api = useApi();
  return useQuery<string[]>({
    queryKey: [...INDEXED_FOLDERS_QUERY_KEY, 'documents', path],
    queryFn: path === null ? skipToken : async () => {
      const result = await api.getFolderDocuments(path);
      if (!result.ok) {
        throw new Error(result.error);
      }
      return result.data;
    },
    staleTime: 30_000,
  });
}

interface SetWatchFolderEnabledArgs {
  path: string;
  enabled: boolean;
}

export function useSetWatchFolderEnabledMutation() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useMutation<void, Error, SetWatchFolderEnabledArgs>({
    mutationFn: async ({ path, enabled }) => {
      const result = enabled
        ? await api.addWatchFolder(path)
        : await api.removeWatchFolder(path);
      if (!result.ok) {
        throw new Error(result.error);
      }
    },
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: INDEXED_FOLDERS_QUERY_KEY }),
        queryClient.invalidateQueries({ queryKey: SETTINGS_QUERY_KEY }),
        queryClient.invalidateQueries({ queryKey: corpusKeys.all }),
      ]);
    },
  });
}

export function useIndexedFoldersActions() {
  const mutation = useSetWatchFolderEnabledMutation();
  return {
    addFolder: (path: string) => mutation.mutateAsync({ path, enabled: true }),
    removeFolder: (path: string) => mutation.mutateAsync({ path, enabled: false }),
    setWatchFolderEnabled: (args: SetWatchFolderEnabledArgs) => mutation.mutateAsync(args),
    ...mutation,
  };
}
