import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { corpusKeys } from '@/shared/queryKeys/corpusKeys';
import { dashboardKeys } from '@/shared/queryKeys/dashboardKeys';
import { LEARNING_SPACE_DOCUMENTS_ROOT } from '@/shared/queryKeys/learningQueryKeys';

import type { QueryClient } from '@tanstack/react-query';

export const LIBRARY_DOCUMENTS_QUERY_KEY = ['library-documents'] as const;
export const CUSTOM_COLLECTIONS_QUERY_KEY = ['custom-collections'] as const;
export const INDEXED_FOLDERS_QUERY_KEY = ['indexed-folders'] as const;
export const CORPUS_SHAPE_QUERY_KEY = ['corpus', 'shape'] as const;
export const THEMES_QUERY_KEY = ['corpus', 'themes'] as const;
export const INDEXING_STATUS_QUERY_KEY = ['indexing', 'status'] as const;
export const INDEXING_ACTIVITIES_QUERY_KEY = ['indexing', 'activities'] as const;
export const CHAT_EMPTY_STATE_STATS_QUERY_KEY = ['chat-empty-state-stats'] as const;
export const SEARCH_ROOT_QUERY_KEY = ['search'] as const;
export const NEIGHBORHOOD_ROOT_QUERY_KEY = ['neighborhood'] as const;
export const SPACES_ROOT_QUERY_KEY = ['spaces'] as const;
export const SPACES_DOCUMENTS_QUERY_KEY = ['spaces', 'documents'] as const;
export const JOURNAL_ENTRIES_ROOT_QUERY_KEY = [...conversationKeys.all, 'journal-entries'] as const;
export const JOURNAL_ENTRY_MESSAGES_ROOT_QUERY_KEY = [...conversationKeys.all, 'journal-entry-messages'] as const;
export const CONVERSATION_MEMORY_ROOT_QUERY_KEY = ['conversationMemory'] as const;
export const CONVERSATION_KNOWLEDGE_ROOT_QUERY_KEY = ['conversationKnowledge'] as const;
export const HUB_PROPOSALS_ROOT_QUERY_KEY = ['hubProposals'] as const;
export const HUB_VAULTS_QUERY_KEY = ['hub', 'vaults'] as const;
export const HUB_MEMORY_ACCESS_ROOT_QUERY_KEY = ['hub', 'memoryAccess'] as const;
export const HUB_DOCUMENT_PROVENANCE_ROOT_QUERY_KEY = ['hub', 'documentProvenance'] as const;

export const libraryContentSearchKey = (
  query: string,
  filterByType: string | null,
  scopeFingerprint: string,
) => ['library-content-search', query, filterByType, scopeFingerprint] as const;

const LIBRARY_MUTATION_INVALIDATION_KEYS = [
  LIBRARY_DOCUMENTS_QUERY_KEY,
  CUSTOM_COLLECTIONS_QUERY_KEY,
  THEMES_QUERY_KEY,
  INDEXED_FOLDERS_QUERY_KEY,
  CORPUS_SHAPE_QUERY_KEY,
  corpusKeys.all,
  dashboardKeys.all,
  CHAT_EMPTY_STATE_STATS_QUERY_KEY,
  SEARCH_ROOT_QUERY_KEY,
  NEIGHBORHOOD_ROOT_QUERY_KEY,
  SPACES_DOCUMENTS_QUERY_KEY,
  LEARNING_SPACE_DOCUMENTS_ROOT,
  INDEXING_ACTIVITIES_QUERY_KEY,
] as const;

/**
 * Invalidates every view derived from the document library after an import,
 * indexing run, or library document mutation.
 */
export async function invalidateAfterLibraryMutation(
  queryClient: QueryClient,
  options?: {
    includeConversations?: boolean;
    includeIndexingStatus?: boolean;
    includeSpaces?: boolean;
  },
): Promise<void> {
  const keys: Array<readonly unknown[]> = [...LIBRARY_MUTATION_INVALIDATION_KEYS];
  if (options?.includeConversations) keys.push(conversationKeys.all);
  if (options?.includeIndexingStatus) keys.push(INDEXING_STATUS_QUERY_KEY);
  if (options?.includeSpaces) keys.push(SPACES_ROOT_QUERY_KEY);
  await Promise.all(keys.map((queryKey) => queryClient.invalidateQueries({ queryKey })));
}
