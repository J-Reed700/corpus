import { QueryClient, QueryCache, MutationCache } from '@tanstack/react-query';

import { ErrorCode } from '@/types/api/errorCodes';
import { diagnostics } from '@/utils/diagnostics/diagnostics';

/**
 * Only transient network / contention codes should retry automatically.
 * Deterministic local SQLite/FS IPC failures (missing file, validation error,
 * permission denied, etc.) fail immediately instead of stalling the UI for
 * 7s across 3 exponential backoff attempts.
 */
const TRANSIENT_QUERY_ERROR_CODES: ReadonlySet<string> = new Set<string>([
  ErrorCode.NETWORK_ERROR,
  ErrorCode.TIMEOUT,
  ErrorCode.RATE_LIMIT_EXCEEDED,
  ErrorCode.SERVICE_NOT_AVAILABLE,
  ErrorCode.DATABASE_BUSY,
]);

/** Protocol retry cap for transient network/contention query errors (1s + 2s + 4s backoff). */
const MAX_TRANSIENT_QUERY_RETRIES = 3;

function extractErrorCode(error: unknown): string | null {
  if (!error || typeof error !== 'object') return null;
  const record = error as { code?: unknown; details?: { code?: unknown } };
  if (typeof record.code === 'string') return record.code;
  if (record.details && typeof record.details === 'object' && typeof record.details.code === 'string') {
    return record.details.code;
  }
  return null;
}

/**
 * Default TanStack Query retry predicate: retries up to 3 times ONLY for
 * transient network/contention error codes, returning `false` for deterministic
 * local SQLite/filesystem IPC errors.
 */
export function shouldRetryQuery(failureCount: number, error: unknown): boolean {
  if (failureCount >= MAX_TRANSIENT_QUERY_RETRIES) return false;
  const code = extractErrorCode(error);
  return code !== null && TRANSIENT_QUERY_ERROR_CODES.has(code);
}

/**
 * React Query Client Configuration
 *
 * Configures the global QueryClient instance with optimized defaults for the Recall desktop app.
 *
 * **Configuration rationale**:
 * - `staleTime: 1000 * 60 * 5` (5 minutes) - Data considered fresh for 5 minutes to reduce unnecessary refetches
 * - `gcTime: 1000 * 60 * 30` (30 minutes) - Cache persists for 30 minutes after queries become inactive
 * - `retry: shouldRetryQuery` - Retry only transient/network errors up to 3 times; fail fast on deterministic local IPC errors
 * - `refetchOnWindowFocus: false` - Don't refetch on window focus (desktop app behavior)
 * - `refetchOnReconnect: true` - Refetch when network reconnects (important for sync)
 * - `networkMode: 'always'` - The data is local, so going offline must not pause reads or saves
 *
 * @see https://tanstack.com/query/latest/docs/reference/QueryClient
 *
 * @example
 * ```tsx
 * import { QueryClientProvider } from '@tanstack/react-query';
 * import { queryClient } from '@/lib/query/queryClient';
 *
 * <QueryClientProvider client={queryClient}>
 *   <App />
 * </QueryClientProvider>
 * ```
 */
export const queryClient = new QueryClient({
  queryCache: new QueryCache({ onError: (error) => diagnostics.capture(error, 'Background query') }),
  mutationCache: new MutationCache({ onError: (error) => diagnostics.capture(error, 'Save operation') }),
  defaultOptions: {
    queries: {
      networkMode: 'always',

      // How long data is considered fresh (5 minutes)
      staleTime: 1000 * 60 * 5,

      // How long inactive queries are cached in memory (30 minutes)
      // Previously called 'cacheTime' in v4, renamed to 'gcTime' (garbage collection time) in v5
      gcTime: 1000 * 60 * 30,

      // Retry only transient/network failures; fail fast on deterministic local IPC errors.
      retry: shouldRetryQuery,

      // Retry delay function (exponential backoff: 1s, 2s, 4s)
      retryDelay: (attemptIndex) => Math.min(1000 * 2 ** attemptIndex, 30000),

      // Don't refetch on window focus (desktop app behavior)
      refetchOnWindowFocus: false,

      // Refetch when network reconnects (important for multi-device sync)
      refetchOnReconnect: true,

      // Revalidate stale or invalidated data when returning to a screen. Fresh
      // data still uses the cache. `false` also suppresses invalidated queries,
      // hiding changes completed in the background until the next poll.
      refetchOnMount: true,
    },
    mutations: {
      networkMode: 'always',

      // A failed response can follow a committed write. Only mutations with
      // durable idempotency guarantees may opt in to automatic retries.
      retry: false,
    },
  },
});

export const INDEXED_FOLDERS_QUERY_KEY = ['indexed-folders'] as const;
export const SETTINGS_QUERY_KEY = ['settings'] as const;
export const ACTIVE_MODELS_QUERY_KEY = ['active-models'] as const;
export const WORKSPACE_NOTES_QUERY_KEY = ['workspace-notes'] as const;
