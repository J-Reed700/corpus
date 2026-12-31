import {
  CONVERSATION_KNOWLEDGE_ROOT_QUERY_KEY,
  CONVERSATION_MEMORY_ROOT_QUERY_KEY,
  HUB_MEMORY_ACCESS_ROOT_QUERY_KEY,
  HUB_PROPOSALS_ROOT_QUERY_KEY,
  HUB_VAULTS_QUERY_KEY,
} from '@/shared/queryKeys/libraryKeys';

import type { QueryClient } from '@tanstack/react-query';

export const MEMORY_ROOT_QUERY_KEY = ['memory'] as const;

/**
 * Invalidates every view of a memory: the Memory page, the in-chat drawers, and
 * who outside Sourcework can read it.
 */
export async function invalidateAllMemoryQueries(queryClient: QueryClient): Promise<void> {
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: MEMORY_ROOT_QUERY_KEY }),
    queryClient.invalidateQueries({ queryKey: CONVERSATION_MEMORY_ROOT_QUERY_KEY }),
    queryClient.invalidateQueries({ queryKey: CONVERSATION_KNOWLEDGE_ROOT_QUERY_KEY }),
    queryClient.invalidateQueries({ queryKey: HUB_PROPOSALS_ROOT_QUERY_KEY }),
    queryClient.invalidateQueries({ queryKey: HUB_VAULTS_QUERY_KEY }),
    queryClient.invalidateQueries({ queryKey: HUB_MEMORY_ACCESS_ROOT_QUERY_KEY }),
  ]);
}
