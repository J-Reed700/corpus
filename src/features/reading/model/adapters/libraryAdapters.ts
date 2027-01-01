import type { RecentDocument } from '@/lib/bindings';
import { formatSourceLocation } from '@/shared/sources/passageLocator';
import type { DocumentMetadata, SearchResult } from '@/types';
import type { PassageLocator, SourceWithMetadata } from '@/types/domain/conversation';
import type { CorpusEntryDto, CorpusSearchHitDto, CorpusSourceDto } from '@/types/domain/corpus';
import { isHttpUrl } from '@/utils/files/sourcePreview';

import {
  fileNameFromPathOrUrl,
  realDocumentId,
  resolveMimeType,
  type ResolvedReaderTarget,
} from './shared';

/** Construct a reader target from a bare file path or URL (used by legacy callers). */
export function fromFilePath(filePath: string, title?: string): ResolvedReaderTarget {
  const trimmed = filePath.trim();
  const web = isHttpUrl(trimmed);
  const fileName = title?.trim() || fileNameFromPathOrUrl(trimmed);
  return {
    source: {
      documentId: web ? `web:${trimmed}` : trimmed,
      vaultDocumentId: null,
      chunkId: web ? `web:${trimmed}` : `${trimmed}#0`,
      fileName,
      filePath: trimmed,
      mimeType: resolveMimeType(null, trimmed, web ? 'web' : 'document'),
      category: web ? 'web' : 'document',
      content: '',
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: new Date(0).toISOString(),
    },
    locator: null,
  };
}

/** Library (`FileBrowser`) document -> unified reader target. */
export function fromDocumentMetadata(doc: DocumentMetadata): ResolvedReaderTarget {
  const web = doc.web;
  return {
    source: {
      documentId: doc.id,
      vaultDocumentId: doc.id,
      chunkId: `${doc.id}#0`,
      fileName: doc.fileName || fileNameFromPathOrUrl(doc.filePath),
      filePath: doc.filePath,
      mimeType: resolveMimeType(doc.fileType, doc.filePath, doc.category),
      category: doc.category || (web ? 'web' : 'document'),
      content: '',
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: doc.modifiedAt || doc.indexedAt || new Date(0).toISOString(),
    },
    locator: null,
  };
}

function joinCorpusPath(rootPath: string | null, entryPath: string, sourceId: string): string {
  const cleanedEntry = entryPath.replace(/^\/+/, '');
  if (rootPath) {
    const cleanedRoot = rootPath.replace(/[/\\]+$/, '');
    return cleanedEntry ? `${cleanedRoot}/${cleanedEntry}` : cleanedRoot;
  }
  return `corpus:${sourceId}/${cleanedEntry}`;
}

/**
 * Unified `CorpusSource` entry (optionally from a search hit) -> unified reader target.
 *
 * Carries capability-gated `corpusRef` metadata so the reader streams text/bytes
 * through the corpus plugin without widening `AllowedRoots` or `asset://` scope.
 */
export function fromCorpusEntry(
  corpusSource: CorpusSourceDto,
  entry: CorpusEntryDto,
  hit?: CorpusSearchHitDto,
): ResolvedReaderTarget {
  const entryPath = entry.path.replace(/^\/+/, '');
  const filePath = joinCorpusPath(corpusSource.rootPath, entryPath, corpusSource.id);
  const fileName = entry.name || fileNameFromPathOrUrl(entryPath);
  const documentId = `corpus:${corpusSource.id}:${entryPath}`;
  const line = hit?.startLine ?? null;
  const chunkId = line !== null ? `${documentId}#L${line}` : `${documentId}#0`;
  const snippet = hit?.snippet?.trim() ?? '';
  const lineLabel =
    hit?.startLine != null
      ? hit.endLine != null && hit.endLine !== hit.startLine
        ? `L${hit.startLine}–L${hit.endLine}`
        : `L${hit.startLine}`
      : undefined;

  const source: SourceWithMetadata = {
    documentId,
    chunkId,
    fileName,
    filePath,
    mimeType: resolveMimeType(entry.extension, entryPath, 'document'),
    category: entry.language || corpusSource.name || 'document',
    content: snippet,
    excerpt: snippet || undefined,
    score: hit ? Math.max(0, hit.score) : 1,
    fileSizeBytes: Math.max(0, entry.sizeBytes ?? 0),
    modifiedAt: entry.modifiedAt ?? new Date(0).toISOString(),
    corpusRef: {
      sourceId: corpusSource.id,
      entryPath,
      rootPath: corpusSource.rootPath,
      line,
      canOpenInExplorer: Boolean(corpusSource.capabilities.openInExplorer && corpusSource.rootPath),
      canRevealInFileManager: Boolean(corpusSource.capabilities.revealInFileManager),
    },
  };

  const locator: PassageLocator | null =
    snippet || lineLabel
      ? {
          text: snippet,
          chunkId,
          label: lineLabel,
        }
      : null;

  return { source, locator };
}

/** Global Search (`SearchInterface`) result -> unified reader target with passage locator. */
export function fromSearchResult(result: SearchResult): ResolvedReaderTarget {
  const meta = result.metadata ?? {};
  const rawPath = (result.path ?? (typeof meta.path === 'string' ? meta.path : '') ?? '').trim();
  const url = typeof meta.url === 'string' && isHttpUrl(meta.url) ? meta.url.trim() : isHttpUrl(rawPath) ? rawPath : null;
  const effectivePath = url ?? rawPath;
  const documentId = (result.documentId ?? result.id ?? effectivePath).trim();
  const category = typeof meta.category === 'string' ? meta.category : url ? 'web' : 'document';
  const fileType = typeof meta.file_type === 'string' ? meta.file_type : null;
  const fileSize = typeof meta.file_size === 'number' && Number.isFinite(meta.file_size) ? meta.file_size : 0;
  const modifiedAt =
    (typeof meta.updated_at === 'string' && meta.updated_at) ||
    (typeof meta.created_at === 'string' && meta.created_at) ||
    new Date(0).toISOString();
  const pageNumber =
    typeof meta.page_number === 'number'
      ? meta.page_number
      : typeof meta.pageNumber === 'number'
        ? meta.pageNumber
        : undefined;
  const section = typeof meta.section === 'string' && meta.section.trim().length > 0 ? meta.section : undefined;
  const chunkIndex =
    typeof result.position === 'number'
      ? result.position
      : typeof meta.chunk_index === 'number'
        ? meta.chunk_index
        : undefined;
  const chunkId = result.chunkId || result.id || `${documentId}#${chunkIndex ?? 0}`;
  const snippet = (result.content ?? '').trim();

  const source: SourceWithMetadata = {
    documentId: documentId || 'search-result',
    vaultDocumentId: realDocumentId(result.documentId),
    chunkId,
    fileName: result.title?.trim() || (typeof meta.filename === 'string' ? meta.filename : '') || fileNameFromPathOrUrl(effectivePath),
    filePath: effectivePath || documentId,
    mimeType: resolveMimeType(fileType, effectivePath, category),
    category,
    content: snippet,
    excerpt: snippet || undefined,
    highlights: result.highlights,
    section,
    chunkIndex,
    pageNumber,
    score: Number.isFinite(result.score) ? Math.max(0, result.score) : 1,
    fileSizeBytes: Math.max(0, fileSize),
    modifiedAt,
  };

  const locator: PassageLocator | null =
    snippet || pageNumber !== undefined || chunkIndex !== undefined
      ? {
          text: snippet,
          chunkId,
          chunkIndex,
          page: pageNumber,
          highlights: result.highlights,
          label: formatSourceLocation({ section, chunkId, pageNumber }) ?? undefined,
        }
      : null;

  return { source, locator };
}

/** Dashboard (`RecentDocument`) -> unified reader target. */
export function fromRecentDocument(doc: RecentDocument): ResolvedReaderTarget {
  const id = doc.documentId || doc.id;
  const filePath = doc.documentPath || id;
  const web = isHttpUrl(filePath);
  return {
    source: {
      documentId: id,
      vaultDocumentId: realDocumentId(id),
      chunkId: `${id}#0`,
      fileName: doc.documentName || fileNameFromPathOrUrl(filePath),
      filePath,
      mimeType: resolveMimeType(doc.fileType, filePath, web ? 'web' : 'document'),
      category: web ? 'web' : 'document',
      content: '',
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: doc.lastAccessedAt || new Date(0).toISOString(),
    },
    locator: null,
  };
}
