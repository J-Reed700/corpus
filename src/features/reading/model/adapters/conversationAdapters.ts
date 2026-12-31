import type { ConversationLinkedDocumentDto, StudySourceDto } from '@/lib/bindings';
import type { PassageLocator, SourceWithMetadata } from '@/types/domain/conversation';
import { getSourceExternalUrl, isHttpUrl } from '@/utils/files/sourcePreview';

import {
  fileNameFromPathOrUrl,
  realDocumentId,
  resolveMimeType,
  type ResolvedReaderTarget,
} from './shared';

/** Flashcard / Study recall citation (`StudySourceDto`) -> unified reader target. */
export function fromStudySource(
  studySource: StudySourceDto,
  conversationId?: string,
): ResolvedReaderTarget {
  const externalUrl = studySource.url?.trim() && isHttpUrl(studySource.url) ? studySource.url.trim() : null;
  const rawPath = studySource.filePath?.trim() || '';
  const effectivePath = externalUrl ?? rawPath;
  const web = Boolean(externalUrl || isHttpUrl(effectivePath));
  const excerpt = studySource.excerpt?.trim() || '';
  const documentId = studySource.documentId?.trim() || (web ? `web:${effectivePath}` : effectivePath || `study-${studySource.citationId}`);
  const chunkId = studySource.chunkId?.trim() || `${documentId}#cite-${studySource.citationId}`;

  const source: SourceWithMetadata = {
    documentId,
    vaultDocumentId: realDocumentId(studySource.documentId),
    chunkId,
    fileName: studySource.fileName?.trim() || fileNameFromPathOrUrl(effectivePath, 'Saved source'),
    filePath: effectivePath || documentId,
    mimeType: resolveMimeType(null, effectivePath, web ? 'web' : 'document'),
    category: web ? 'web' : 'document',
    content: excerpt,
    excerpt: excerpt || undefined,
    score: 1,
    fileSizeBytes: 0,
    modifiedAt: new Date(0).toISOString(),
    citationId: studySource.citationId,
    ...(studySource.support
      ? {
          anchoredBy: [
            {
              occurrence: 0,
              relation: studySource.support.relation,
              anchors: studySource.support.anchors,
            },
          ],
          anchorBase: 0,
        }
      : {}),
    conversationId,
  };

  const locator: PassageLocator | null = excerpt
    ? {
        text: excerpt,
        chunkId,
      }
    : null;

  return { source, locator };
}

/** Chat linked document (`ConversationLinkedDocumentDto`) -> unified reader target. */
export function fromConversationLinkedDocument(
  doc: ConversationLinkedDocumentDto,
  conversationId?: string,
): ResolvedReaderTarget {
  const web = isHttpUrl(doc.filePath) || doc.category.toLowerCase().includes('web');
  return {
    source: {
      documentId: doc.documentId,
      vaultDocumentId: doc.documentId,
      chunkId: `${doc.documentId}#0`,
      fileName: doc.fileName || fileNameFromPathOrUrl(doc.filePath),
      filePath: doc.filePath,
      mimeType: resolveMimeType(doc.fileType, doc.filePath, doc.category),
      category: doc.category || (web ? 'web' : 'document'),
      content: '',
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: doc.lastReferencedAt || doc.indexedAt || new Date(0).toISOString(),
      conversationId,
    },
    locator: null,
  };
}

export interface WebSourceInput {
  url: string;
  title?: string | null;
  label?: string | null;
  excerpt?: string | null;
  content?: string | null;
  fetchedAt?: string | null;
  truncated?: boolean;
}

/**
 * Chat web source or ResearchDeck page -> unified reader target.
 * If the conversation already holds a full `SourceWithMetadata` (with `webSnapshot`)
 * for the same URL, enriches from it so Reader view has the full captured text.
 */
export function fromConversationWebSource(
  web: WebSourceInput,
  conversationId?: string,
  existingSources?: readonly SourceWithMetadata[],
): ResolvedReaderTarget {
  const url = web.url.trim();
  const normalizedTarget = url.toLowerCase().replace(/\/+$/, '');
  const matched = existingSources?.find((candidate) => {
    const candidateUrl = getSourceExternalUrl(candidate) ?? (isHttpUrl(candidate.filePath) ? candidate.filePath : null);
    if (!candidateUrl) return false;
    return candidateUrl.trim().toLowerCase().replace(/\/+$/, '') === normalizedTarget;
  });

  if (matched) {
    return {
      source: {
        ...matched,
        conversationId: conversationId ?? matched.conversationId,
      },
      locator: null,
    };
  }

  const title = web.title?.trim() || web.label?.trim() || fileNameFromPathOrUrl(url, url);
  const fullText = web.content?.trim() || '';
  const excerpt = web.excerpt?.trim() || fullText;

  return {
    source: {
      documentId: `web:${url}`,
      vaultDocumentId: null,
      chunkId: `web:${url}`,
      fileName: title,
      filePath: url,
      mimeType: 'text/html',
      category: 'web',
      content: excerpt,
      excerpt: excerpt || undefined,
      webSnapshot: fullText
        ? {
            url,
            title,
            text: fullText,
            fetchedAt: web.fetchedAt ?? null,
            truncated: Boolean(web.truncated),
          }
        : undefined,
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: web.fetchedAt ?? new Date(0).toISOString(),
      conversationId,
    },
    locator: null,
  };
}

export interface JournalSourceInput {
  documentId?: string | null;
  fileName: string;
  filePath: string;
  excerpt?: string;
  category?: string;
  citationIndex?: number;
}

/** Journal entry source (`EntryFromConversation`) -> unified reader target. */
export function fromJournalSource(
  item: JournalSourceInput,
  conversationId?: string,
  existingSources?: readonly SourceWithMetadata[],
): ResolvedReaderTarget {
  const rawPath = item.filePath.trim();
  const pathFromUri = rawPath.startsWith('file://')
    ? decodeURIComponent(rawPath.replace(/^file:\/\//, ''))
    : rawPath;
  const web = isHttpUrl(pathFromUri) || (item.category ?? '').toLowerCase().includes('web');

  if (web && existingSources?.length) {
    const normalizedTarget = pathFromUri.toLowerCase().replace(/\/+$/, '');
    const matched = existingSources.find((candidate) => {
      const candidateUrl = getSourceExternalUrl(candidate) ?? (isHttpUrl(candidate.filePath) ? candidate.filePath : null);
      return candidateUrl?.trim().toLowerCase().replace(/\/+$/, '') === normalizedTarget;
    });
    if (matched) {
      const excerpt = item.excerpt?.trim() || matched.excerpt || matched.content;
      return {
        source: {
          ...matched,
          excerpt: excerpt || matched.excerpt,
          citationId: item.citationIndex ?? matched.citationId,
          conversationId: conversationId ?? matched.conversationId,
        },
        locator: excerpt ? { text: excerpt, chunkId: matched.chunkId } : null,
      };
    }
  }

  const excerpt = item.excerpt?.trim() || '';
  const rawDocumentId = item.documentId?.trim() || '';
  const documentId = rawDocumentId || (web ? `web:${pathFromUri}` : pathFromUri || item.fileName);
  const chunkId = `${documentId}#${item.citationIndex ?? 0}`;

  return {
    source: {
      documentId,
      vaultDocumentId: realDocumentId(rawDocumentId),
      chunkId,
      fileName: item.fileName?.trim() || fileNameFromPathOrUrl(pathFromUri),
      filePath: pathFromUri,
      mimeType: resolveMimeType(null, pathFromUri, item.category ?? (web ? 'web' : 'document')),
      category: item.category || (web ? 'web' : 'document'),
      content: excerpt,
      excerpt: excerpt || undefined,
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: new Date(0).toISOString(),
      citationId: item.citationIndex,
      conversationId,
    },
    locator: excerpt ? { text: excerpt, chunkId } : null,
  };
}
