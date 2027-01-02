import { useEffect } from 'react';

import { keepPreviousData, type QueryClient, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { listen } from '@tauri-apps/api/event';

import { useApi } from '@/contexts/ApiContext';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import { failureToError } from '@/lib/errors/errorHandling';
import {
  INDEXING_ACTIVITIES_QUERY_KEY,
  INDEXING_STATUS_QUERY_KEY,
  invalidateAfterLibraryMutation,
} from '@/shared/queryKeys/libraryKeys';
import type { IndexStatus } from '@/types';
import { ErrorCode } from '@/types/api/errorCodes';
import type { IndexingActivity } from '@/types/api/files';
import type { IndexingSnapshot } from '@/types/api/indexing';

import type { UnlistenFn } from '@tauri-apps/api/event';

export { INDEXING_ACTIVITIES_QUERY_KEY, INDEXING_STATUS_QUERY_KEY };

const ACTIVE_STATUSES: ReadonlySet<IndexStatus> = new Set<IndexStatus>(['scanning', 'processing']);

const EMPTY_SNAPSHOT: IndexingSnapshot = {
  totalFiles: 0,
  processed: 0,
  failed: 0,
  status: 'idle',
  percentage: 0,
  paused: false,
  failures: [],
};

/** True while the index is scanning or processing. */
export function isIndexingActive(snapshot: IndexingSnapshot | undefined): boolean {
  return snapshot ? ACTIVE_STATUSES.has(snapshot.status) : false;
}

type ProgressSubscriber = (payload: Partial<IndexingSnapshot>) => void;

const progressSubscribers = new Set<ProgressSubscriber>();
let progressListening: Promise<UnlistenFn> | null = null;
let resolvedProgressUnlisten: UnlistenFn | null = null;

function onIndexingProgress(subscriber: ProgressSubscriber): () => void {
  progressSubscribers.add(subscriber);
  if (!progressListening) {
    const promise = listen<Partial<IndexingSnapshot>>('indexing://progress', (event) => {
      for (const notify of [...progressSubscribers]) notify(event.payload);
    })
      .then((fn) => {
        if (progressListening === promise) {
          resolvedProgressUnlisten = fn;
        }
        return fn;
      })
      .catch((err: unknown) => {
        if (progressListening === promise) {
          progressListening = null;
          resolvedProgressUnlisten = null;
        }
        console.error('[useIndexingStatusQuery] failed to subscribe to indexing progress:', err);
        return () => undefined;
      });
    progressListening = promise;
  }
  return () => {
    progressSubscribers.delete(subscriber);
    if (progressSubscribers.size > 0 || !progressListening) return;
    const attached = progressListening;
    const immediateUnlisten = resolvedProgressUnlisten;
    progressListening = null;
    resolvedProgressUnlisten = null;
    if (immediateUnlisten) {
      immediateUnlisten();
    } else {
      void attached.then((unlisten) => unlisten());
    }
  };
}

function invalidateViewsAfterIndexing(queryClient: QueryClient): void {
  void invalidateAfterLibraryMutation(queryClient);
}

/**
 * Single-mount subscriber for `indexing://progress` events. Mount once at the
 * app root (`App.tsx`) so multiple `useIndexingStatusQuery()` consumers never
 * attach duplicate listeners or fire duplicate invalidations.
 */
export function useIndexingProgressListener(): void {
  const queryClient = useQueryClient();

  useEffect(() => onIndexingProgress((payload) => {
    let indexingFinished = false;
    // The event payload is the engine's own progress struct: camelCase, but
    // without `paused` or `failures`. Merge rather than replace, or the
    // failure list blinks empty on every progress tick.
    queryClient.setQueryData<IndexingSnapshot>(INDEXING_STATUS_QUERY_KEY, (prev) => {
      const base = prev ?? EMPTY_SNAPSHOT;
      const next: IndexingSnapshot = {
        ...base,
        ...payload,
        paused: payload.paused ?? base.paused,
        failures: payload.failures ?? base.failures,
      };
      if (
        prev?.totalFiles === next.totalFiles &&
        prev.processed === next.processed &&
        prev.failed === next.failed &&
        prev.currentFile === next.currentFile &&
        prev.status === next.status &&
        prev.percentage === next.percentage &&
        prev.paused === next.paused &&
        prev.failures === next.failures
      ) {
        return prev;
      }
      if (isIndexingActive(base) && !isIndexingActive(next)) {
        indexingFinished = true;
      }
      return next;
    });
    if (indexingFinished) {
      invalidateViewsAfterIndexing(queryClient);
    }
  }), [queryClient]);
}

/**
 * The index's live state. `useIndexingProgressListener` keeps the cache live
 * via `indexing://progress`; the 2s poll is a safety net while a run is active
 * in case a lagged broadcast drops an event, and stops completely when idle.
 */
export function useIndexingStatusQuery() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useQuery<IndexingSnapshot>({
    queryKey: INDEXING_STATUS_QUERY_KEY,
    queryFn: async () => {
      const prev = queryClient.getQueryData<IndexingSnapshot>(INDEXING_STATUS_QUERY_KEY);
      const result = await api.getIndexProgress();
      if (!result.ok) {
        throw new Error(result.error);
      }
      if (isIndexingActive(prev) && !isIndexingActive(result.data)) {
        invalidateViewsAfterIndexing(queryClient);
      }
      return result.data;
    },
    refetchInterval: (query) => (isIndexingActive(query.state.data) ? 2000 : false),
    refetchIntervalInBackground: false,
    staleTime: 1000,
  });
}

/** Recent indexing activity. Only mounted where it is shown (popover, Settings). */
export function useIndexingActivitiesQuery(limit = 25, enabled = true) {
  const api = useApi();
  return useQuery<IndexingActivity[]>({
    queryKey: [...INDEXING_ACTIVITIES_QUERY_KEY, limit],
    queryFn: async () => {
      const result = await api.getIndexingActivities(limit);
      if (!result.ok) {
        throw new Error(result.error);
      }
      return result.data;
    },
    enabled,
    placeholderData: keepPreviousData,
    staleTime: 15_000,
  });
}

export type IndexingControlAction = 'pause' | 'resume' | 'cancel';

/** Pause / Resume / Stop. Each invalidates the status query on settle. */
export function useIndexingControlMutation() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useMutation<void, Error, IndexingControlAction>({
    mutationFn: async (action) => {
      const result =
        action === 'pause'
          ? await api.pauseIndexing()
          : action === 'resume'
            ? await api.resumeIndexing()
            : await api.cancelIndexing();
      if (!result.ok) {
        throw new Error(result.error);
      }
    },
    onSettled: () => {
      void queryClient.invalidateQueries({ queryKey: INDEXING_STATUS_QUERY_KEY });
    },
  });
}

/**
 * Forget one entry in the run's failure list.
 *
 * The list is engine state read back by `getIndexProgress`, so a row the user
 * has dealt with has to be cleared there — a local `useState` dismissal
 * reappears as soon as another view reads the snapshot. Best effort: an older
 * backend without the command, or a path that has already aged out, must not
 * turn a successful retry or removal into an error.
 */
async function clearFailureQuietly(path: string, api: ApiClient = VaultAPI): Promise<void> {
  try {
    await api.clearIndexingFailure(path);
  } catch {
    // The file is retried or removed either way; the row is what's left.
  }
}

/**
 * Retry one failed file. Tries `indexFile` first — a file that failed has no
 * `documents` row (the index transaction rolls it back), so `reindexFile` would
 * return NotFound. Falls back to `reindexFile` when the path is already indexed.
 */
export function useRetryIndexedFileMutation() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useMutation<void, Error, string>({
    mutationFn: async (path) => {
      const indexed = await api.indexFile(path);
      if (indexed.ok) {
        await clearFailureQuietly(path, api);
        return;
      }
      const reindexed = await api.reindexFile(path);
      if (!reindexed.ok) {
        // Without a document there was nothing to reindex: the file failed for
        // the reason indexing gave.
        const neverIndexed = reindexed.details?.code === ErrorCode.NOT_FOUND;
        throw failureToError(neverIndexed || !reindexed.error ? indexed : reindexed);
      }
      await clearFailureQuietly(path, api);
    },
    onSuccess: () => {
      void invalidateAfterLibraryMutation(queryClient, { includeIndexingStatus: true });
    },
  });
}

/** Forget failures the user has read and dismissed; the files are left alone. */
export function useClearIndexingFailuresMutation() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useMutation<void, Error, readonly string[]>({
    mutationFn: async (paths) => {
      for (const path of paths) {
        const cleared = await api.clearIndexingFailure(path);
        if (!cleared.ok) throw failureToError(cleared);
      }
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: INDEXING_STATUS_QUERY_KEY }),
  });
}

/** Drop a file from the index and from the failure list. */
export function useRemoveIndexedFileMutation() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useMutation<void, Error, string>({
    mutationFn: async (path) => {
      const result = await api.removeIndexedFile(path);
      if (!result.ok) {
        throw failureToError(result);
      }
      await clearFailureQuietly(path, api);
    },
    onSuccess: () => {
      void invalidateAfterLibraryMutation(queryClient, { includeIndexingStatus: true });
    },
  });
}
