/**
 * Unified CorpusSource domain and wire DTO types.
 *
 * Re-exported type-only from Specta-generated `@/lib/bindings` so consumer
 * features (`corpus`, `files`, `reading`, `explorer`) never drift from Rust
 * contracts and never statically value-import `@/lib/bindings`.
 */
import type {
  CorpusCapabilities,
  CorpusEntryContentDto,
  CorpusEntryDto,
  CorpusEntryKind,
  CorpusEntryPageDto,
  CorpusIndexState,
  CorpusIndexSummaryDto,
  CorpusListMode,
  CorpusListRequestDto,
  CorpusProviderErrorDto,
  CorpusSearchHitDto,
  CorpusSearchMatchKind,
  CorpusSearchPageDto,
  CorpusSearchRequestDto,
  CorpusSourceDto,
  CorpusSourceId,
  CorpusSourceListDto,
} from '@/lib/bindings';

export type {
  CorpusCapabilities,
  CorpusEntryContentDto,
  CorpusEntryDto,
  CorpusEntryKind,
  CorpusEntryPageDto,
  CorpusIndexState,
  CorpusIndexSummaryDto,
  CorpusListMode,
  CorpusListRequestDto,
  CorpusProviderErrorDto,
  CorpusSearchHitDto,
  CorpusSearchMatchKind,
  CorpusSearchPageDto,
  CorpusSearchRequestDto,
  CorpusSourceDto,
  CorpusSourceId,
  CorpusSourceListDto,
};

export interface CorpusListRequestInput {
  sourceId: CorpusSourceId;
  parentPath?: string;
  mode: CorpusListMode;
  query?: string | null;
  extension?: string | null;
  cursor?: string | null;
  pageSize?: number | null;
}

export interface CorpusSearchRequestInput {
  sourceId: CorpusSourceId;
  query: string;
  pathPrefix?: string | null;
  cursor?: string | null;
  pageSize?: number | null;
}

/**
 * Capability-annotated reference attached to a `SourceWithMetadata` when
 * opened in the unified Reader from a `CorpusSource`.
 */
export interface CorpusSourceRef {
  sourceId: CorpusSourceId;
  entryPath: string;
  rootPath?: string | null;
  line?: number | null;
  canOpenInExplorer?: boolean;
  canRevealInFileManager?: boolean;
}
