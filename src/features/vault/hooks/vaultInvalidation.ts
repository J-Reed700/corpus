import { WORKSPACE_NOTES_QUERY_KEY } from '@/lib/query/queryClient';
import { dashboardKeys } from '@/shared/queryKeys/dashboardKeys';
import {
  JOURNAL_ENTRIES_ROOT_QUERY_KEY,
  SEARCH_ROOT_QUERY_KEY,
} from '@/shared/queryKeys/libraryKeys';

import type { QueryClient } from '@tanstack/react-query';

/**
 * Invalidates every view affected when an external vault edit, deletion,
 * rescan, or conflict modifies workspace notes on disk.
 */
export function invalidateVaultQueries(queryClient: QueryClient): void {
  void queryClient.invalidateQueries({ queryKey: WORKSPACE_NOTES_QUERY_KEY });
  void queryClient.invalidateQueries({ queryKey: JOURNAL_ENTRIES_ROOT_QUERY_KEY });
  void queryClient.invalidateQueries({ queryKey: dashboardKeys.all });
  void queryClient.invalidateQueries({ queryKey: SEARCH_ROOT_QUERY_KEY });
}
