import type * as Wire from '@/lib/bindings';
import { apiCall } from '@/shared/ipc/transport';
import type {
  ApiResult,
  SearchOptions,
  SearchResult,
  SimilarDocumentDto,
} from '@/types';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function toSearchResult(raw: unknown): SearchResult | null {
  if (
    !isRecord(raw) ||
    typeof raw.id !== 'string' ||
    !raw.id ||
    typeof raw.title !== 'string' ||
    typeof raw.content !== 'string' ||
    typeof raw.score !== 'number' ||
    !Number.isFinite(raw.score)
  ) {
    return null;
  }

  return {
    id: raw.id,
    title: raw.title,
    content: raw.content,
    score: raw.score,
    path: typeof raw.path === 'string' ? raw.path : null,
    documentId: typeof raw.documentId === 'string' ? raw.documentId : null,
    position: typeof raw.position === 'number' ? raw.position : null,
    vectorScore: typeof raw.vectorScore === 'number' ? raw.vectorScore : null,
    bm25Score: typeof raw.bm25Score === 'number' ? raw.bm25Score : null,
    vectorRank: typeof raw.vectorRank === 'number' ? raw.vectorRank : null,
    bm25Rank: typeof raw.bm25Rank === 'number' ? raw.bm25Rank : null,
    metadata: isRecord(raw.metadata) ? raw.metadata : {},
    highlights: Array.isArray(raw.highlights)
      ? raw.highlights.filter((item): item is string => typeof item === 'string')
      : undefined,
  };
}

function validateSearchResultList(
  items: unknown,
  fallbackError: string,
): ApiResult<SearchResult[]> {
  if (!Array.isArray(items)) {
    return { ok: false, error: `${fallbackError}: invalid search response` };
  }
  const normalized = items.map(toSearchResult);
  if (normalized.some((item) => item === null)) {
    return { ok: false, error: `${fallbackError}: invalid search response` };
  }
  return { ok: true, data: normalized as SearchResult[] };
}

export const searchApi = {
  /**
   * Searches indexed documents using configurable search options.
   * Supports semantic search via embeddings, with optional filters and ranking.
   */
  searchDocuments: async (
    options: SearchOptions,
  ): Promise<ApiResult<SearchResult[]>> => {
    const response = await apiCall('search_documents', {
      options: {
        query: options.query,
        limit: options.limit ?? null,
        filter: options.filter ?? null,
        searchMode: options.searchMode ?? null,
      },
    });
    if (!response.ok) return response;
    const envelope: unknown = response.data;
    const results = isRecord(envelope) ? envelope.results : undefined;
    return validateSearchResultList(results, 'Document search failed');
  },

  /**
   * Executes hybrid search combining semantic and keyword matching.
   * Merges results from embeddings and FTS5, reranked by combined score.
   */
  searchHybrid: async (
    query: string,
    limit?: number,
    searchMode?: 'semantic' | 'keyword' | 'hybrid',
  ): Promise<ApiResult<SearchResult[]>> => {
    const response = await apiCall('hybrid_search', {
      args: {
        query,
        limit: limit ?? 10,
        search_mode: searchMode ?? 'hybrid',
      },
    });
    if (!response.ok) return response;
    return validateSearchResultList(response.data, 'Hybrid search failed');
  },

  /**
   * Finds documents whose content is closest to a given document.
   *
   * Document-shaped rather than chunk-shaped: the backend picks a representative
   * chunk, searches, and collapses the hits to one row per document, so the
   * caller never has to know a document's chunk ids.
   */
  findSimilarDocuments: async (
    documentId: string,
    limit?: number,
  ): Promise<ApiResult<SimilarDocumentDto[]>> =>
    apiCall('find_similar_documents', {
      documentId,
      limit,
    }),

  /**
   * Whether the reranker's model is on disk, and the path its download
   * reports as its destination. Search always reranks once it is; until then
   * it returns its first-stage shortlist.
   */
  getRerankerStatus: async (): Promise<ApiResult<Wire.RerankerStatusDto>> =>
    apiCall('reranker_status'),

  /**
   * Starts the reranker download on the shared download manager and returns
   * the status as soon as it is registered, not when the file lands. Follow
   * it in the download list by the status's `path`.
   */
  downloadReranker: async (): Promise<ApiResult<Wire.RerankerStatusDto>> =>
    apiCall('download_reranker'),

  /**
   * Deletes the reranker's model from disk. Refused while its download runs.
   * Returns the fresh status, now not installed.
   */
  removeReranker: async (): Promise<ApiResult<Wire.RerankerStatusDto>> =>
    apiCall('remove_reranker'),
};
