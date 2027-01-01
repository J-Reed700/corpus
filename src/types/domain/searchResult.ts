import type { SearchResultMetadata } from './metadata';
import type { SearchResultDto } from '../../lib/bindings';

/** `metadata` is sent but skipped by the generator; `highlights` and `chunkId` are preserved by the UI. */
export type SearchResult = SearchResultDto & {
  /** Real chunk identifier of the highest-ranked matching chunk when results are grouped by document. */
  chunkId?: string;
  highlights?: string[];
  metadata: Partial<SearchResultMetadata> & Record<string, unknown>;
};
