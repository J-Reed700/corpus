import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import { describeFailure } from '@/lib/errors/errorHandling';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { fetchMemberships } from '@/shared/conversations/memberships';
import { corpusKeys } from '@/shared/queryKeys/corpusKeys';
import { LEARNING_SPACE_DOCUMENTS_ROOT } from '@/shared/queryKeys/learningQueryKeys';
import {
  INDEXING_ACTIVITIES_QUERY_KEY,
  INDEXING_STATUS_QUERY_KEY,
  invalidateAfterLibraryMutation,
  LIBRARY_DOCUMENTS_QUERY_KEY,
  SEARCH_ROOT_QUERY_KEY,
  SPACES_DOCUMENTS_QUERY_KEY,
} from '@/shared/queryKeys/libraryKeys';
import { unwrapApiResult } from '@/types/api/result';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';
import { isHttpUrl } from '@/utils/files/sourcePreview';

type LibraryDocument = Pick<DocumentMetadata, 'id' | 'filePath' | 'fileName'>;

const isAbsolutePath = (path: string) => path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(path);

/** A document came or went: every view of the library reads again. */
const refreshDocumentViews = (client: QueryClient) =>
  invalidateAfterLibraryMutation(client, { includeConversations: true });

/** The spaces a document is filed in. */
export function useDocumentSpaceMembershipsQuery(documentId: string) {
  const api = useApi();
  return useQuery({
    queryKey: conversationKeys.memberships(documentId),
    queryFn: () => fetchMemberships(documentId, api),
  });
}

/** An absolute local path for the document, asking the backend when the row only has an id; `null` for none. */
export async function resolveDocumentPath(doc: LibraryDocument, api: ApiClient = VaultAPI): Promise<string | null> {
  if (!isHttpUrl(doc.filePath) && isAbsolutePath(doc.filePath)) return doc.filePath;
  const result = await api.getFilePathById(doc.id);
  return result.ok ? result.data : null;
}

/** Opens the document in the system viewer, or says to render a web article in the app. */
export const openDocumentFile = (documentId: string, api: ApiClient = VaultAPI) => api.openFileById(documentId);

/** A document's metadata, by id. */
export const fetchDocument = (documentId: string, api: ApiClient = VaultAPI) => api.getDocument(documentId);

/** Opens the file at `path` in the system's default app. */
export const openFilePath = (path: string, api: ApiClient = VaultAPI) => api.openFile(path);

/** The document's file as text, for searching inside it. */
export const readDocumentText = (filePath: string, api: ApiClient = VaultAPI) => api.readFileContent(filePath);

/** Reveals the document's file in Finder or Explorer. */
export async function showDocumentInFolder(documentId: string, api: ApiClient = VaultAPI): Promise<void> {
  const path = unwrapApiResult(await api.getFilePathById(documentId));
  unwrapApiResult(await api.showInFolder(path));
}

const pathFor = async (doc: LibraryDocument, api: ApiClient = VaultAPI) => {
  const path = await resolveDocumentPath(doc, api);
  if (!path) throw new Error('No file path for this document.');
  return path;
};

export interface DeleteDocumentsRequest {
  ids: readonly string[];
  /** Asked before each delete; `true` stops the run there. */
  shouldStop?: () => boolean;
  /** Called after each attempt with how many have been tried. */
  onProgress?: (_attempted: number) => void;
}

export interface DeleteDocumentsOutcome {
  deleted: number;
  errors: string[];
}

/**
 * The library's writes on documents. Each refreshes what it changes:
 * deleting or unindexing a document refreshes every view of the library,
 * filing one in a space refreshes its memberships and the space's lists,
 * and reindexing refreshes the indexing status.
 */
export function useLibraryDocumentActions() {
  const api = useApi();
  const client = useQueryClient();
  const reindex = useMutation({
    mutationFn: async (doc: LibraryDocument) => unwrapApiResult(await api.reindexFile(await pathFor(doc, api))),
    onSuccess: () => Promise.all([
      client.invalidateQueries({ queryKey: INDEXING_STATUS_QUERY_KEY }),
      client.invalidateQueries({ queryKey: INDEXING_ACTIVITIES_QUERY_KEY }),
      client.invalidateQueries({ queryKey: LIBRARY_DOCUMENTS_QUERY_KEY }),
      client.invalidateQueries({ queryKey: corpusKeys.all }),
      client.invalidateQueries({ queryKey: SEARCH_ROOT_QUERY_KEY }),
    ]),
  });
  const removeFromIndex = useMutation({
    mutationFn: async (doc: LibraryDocument) => unwrapApiResult(await api.removeIndexedFile(await pathFor(doc, api))),
    onSuccess: () => Promise.all([
      refreshDocumentViews(client),
      client.invalidateQueries({ queryKey: INDEXING_STATUS_QUERY_KEY }),
    ]),
  });
  const setSpaceMembership = useMutation({
    mutationFn: async ({ documentId, spaceId, assigned }: { documentId: string; spaceId: string; assigned: boolean }) =>
      unwrapApiResult(await api.setDocumentSpaceMembership(documentId, spaceId, assigned)),
    onSuccess: (_result, { documentId }) => Promise.all([
      client.invalidateQueries({ queryKey: conversationKeys.memberships(documentId) }),
      client.invalidateQueries({ queryKey: SPACES_DOCUMENTS_QUERY_KEY }),
      client.invalidateQueries({ queryKey: LEARNING_SPACE_DOCUMENTS_ROOT }),
    ]),
  });
  const addToSpace = useMutation({
    mutationFn: async ({ documentIds, spaceId }: { documentIds: string[]; spaceId: string }) =>
      unwrapApiResult(await api.setDocumentsSpaceMembership(documentIds, spaceId, true)),
    onSuccess: (_result, { documentIds }) => Promise.all([
      ...documentIds.map((documentId) => client.invalidateQueries({ queryKey: conversationKeys.memberships(documentId) })),
      client.invalidateQueries({ queryKey: SPACES_DOCUMENTS_QUERY_KEY }),
      client.invalidateQueries({ queryKey: LEARNING_SPACE_DOCUMENTS_ROOT }),
    ]),
  });
  const deleteDocuments = useMutation({
    mutationFn: async ({ ids, shouldStop, onProgress }: DeleteDocumentsRequest): Promise<DeleteDocumentsOutcome> => {
      const outcome: DeleteDocumentsOutcome = { deleted: 0, errors: [] };
      for (const [index, id] of ids.entries()) {
        if (shouldStop?.()) break;
        const result = await api.deleteDocument(id);
        if (result.ok) outcome.deleted += 1;
        else outcome.errors.push(describeFailure(result) || 'Unknown error');
        onProgress?.(index + 1);
      }
      return outcome;
    },
    // A partial run still deleted something.
    onSettled: () => refreshDocumentViews(client),
  });

  return { reindex, removeFromIndex, setSpaceMembership, addToSpace, deleteDocuments };
}
