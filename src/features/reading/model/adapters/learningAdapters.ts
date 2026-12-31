import type {
  LearningEvidencePassageDto,
  LearningSourceLibraryItemDto,
  LearningSourceVersionDto,
  LearningSourceVersionSummaryDto,
  SupportDto,
} from '@/lib/bindings';
import { isHttpUrl } from '@/utils/files/sourcePreview';

import {
  fileNameFromPathOrUrl,
  resolveMimeType,
  type ResolvedReaderTarget,
} from './shared';

/** Learning Studio library item (`LearningSourceLibraryItemDto`) -> unified reader target. */
export function fromLearningSource(
  item: LearningSourceLibraryItemDto,
  detail?: LearningSourceVersionDto | null,
): ResolvedReaderTarget {
  const version = detail?.version ?? item.activeVersion ?? item.pendingVersion ?? item.versions[0] ?? null;
  const resolvedUrl = version?.resolvedUrl ?? item.requestedUrl ?? (isHttpUrl(item.origin) ? item.origin : null);
  const web = item.kind === 'web' || Boolean(resolvedUrl && isHttpUrl(resolvedUrl));
  const title =
    version?.title?.trim() ||
    item.requestedUrl?.trim() ||
    (item.kind === 'document' ? 'Library document' : 'Saved source');
  const fullText = detail?.fullText?.trim() || version?.excerpt?.trim() || '';
  const acquiredIso = version?.acquiredAt ? new Date(version.acquiredAt).toISOString() : new Date(item.updatedAt).toISOString();
  const filePath = resolvedUrl ?? item.origin;
  const vaultDocumentId = item.kind === 'document' && item.origin ? item.origin : null;
  const documentId = vaultDocumentId ?? (web && resolvedUrl ? `web:${resolvedUrl}` : item.id);

  return {
    source: {
      documentId,
      vaultDocumentId,
      chunkId: version?.id ?? `${documentId}#0`,
      fileName: title,
      filePath,
      mimeType: web ? 'text/html' : resolveMimeType(null, filePath, item.kind),
      category: web ? 'web' : item.kind,
      content: fullText,
      excerpt: version?.excerpt?.trim() || undefined,
      webSnapshot:
        web && fullText
          ? {
              url: resolvedUrl ?? filePath,
              title,
              text: fullText,
              fetchedAt: acquiredIso,
              truncated: Boolean(version?.truncated),
            }
          : undefined,
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: acquiredIso,
    },
    locator: null,
  };
}

/** The web address a lesson's evidence passage was saved from; none when it has no http page. */
export function learningPassageUrl(passage: Pick<LearningEvidencePassageDto, 'url'>): string | null {
  return passage.url?.trim() && isHttpUrl(passage.url) ? passage.url.trim() : null;
}

/** Learning Studio lesson evidence passage (`LearningEvidencePassageDto`) -> unified reader target. A web passage's saved page is its snapshot; its content is the passage, which a reader marks, or the whole text when there is no passage. */
export function fromLearningEvidencePassage(
  passage: LearningEvidencePassageDto,
  citationNumber?: number,
  fullText?: string | null,
): ResolvedReaderTarget {
  const url = learningPassageUrl(passage);
  const web = Boolean(url);
  const passageText = passage.text ?? '';
  const text = passageText.trim() ? passageText : '';
  const savedText = fullText?.trim() ? fullText : '';
  const validCitationNumber =
    typeof citationNumber === 'number' && Number.isInteger(citationNumber) && citationNumber > 0
      ? citationNumber
      : undefined;
  const documentId = url ? `web:${url}` : passage.sourceVersionId || 'passage';
  const chunkId = `${passage.sourceVersionId}:${passage.startByte}-${passage.endByte}`;

  return {
    source: {
      documentId,
      vaultDocumentId: null,
      chunkId,
      fileName:
        passage.title?.trim() ||
        (url
          ? fileNameFromPathOrUrl(url)
          : validCitationNumber !== undefined
            ? `Source ${validCitationNumber}`
            : 'Saved source'),
      filePath: url ?? passage.sourceVersionId,
      mimeType: web ? 'text/html' : 'text/plain',
      category: web ? 'web' : 'document',
      content: text || savedText,
      excerpt: text || undefined,
      webSnapshot:
        url && (savedText || text)
          ? {
              url,
              title: passage.title?.trim() || null,
              text: savedText || text,
              fetchedAt: null,
              truncated: false,
            }
          : undefined,
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: new Date(0).toISOString(),
      ...(validCitationNumber !== undefined ? { citationId: validCitationNumber } : {}),
      anchorBase: web && savedText ? 0 : passage.startByte,
    },
    locator: text
      ? {
          text: text.trim(),
          chunkId,
        }
      : null,
  };
}

export interface LearningSourceVersionReading {
  /** The words a citation quotes from the version; the reader opens on them. */
  quote?: string | null;
  /** The citation's number where the text that cites it numbers them. */
  number?: number;
  /** Backend-verified relation and anchors for this citation. */
  support?: SupportDto | null;
  /** The saved text as it should be read, when that differs from the immutable capture. */
  readerText?: string;
}

/**
 * A Learning Studio saved source version (`LearningSourceVersionDto`) -> unified reader target.
 *
 * Every version is course material, read exactly as saved: an article from its
 * saved text, with no file and no live page behind it. A web version keeps its
 * address only to name the site in the header. The quote, when there is one,
 * is the passage the reader marks.
 */
export function fromLearningSourceVersion(
  detail: Pick<LearningSourceVersionDto, 'sourceId' | 'fullText'> & { version: LearningSourceVersionSummaryDto },
  reading: LearningSourceVersionReading = {},
): ResolvedReaderTarget {
  const { version } = detail;
  const url = version.resolvedUrl?.trim() && isHttpUrl(version.resolvedUrl) ? version.resolvedUrl.trim() : null;
  const text = reading.readerText ?? detail.fullText;
  const quote = reading.quote?.trim() || '';
  const title = version.title?.trim() || (url ? fileNameFromPathOrUrl(url) : 'Saved source');
  const acquired = Number.isFinite(version.acquiredAt) ? new Date(version.acquiredAt).toISOString() : null;
  const chunkId = quote ? `${version.id}#${quoteKey(quote)}` : `${version.id}#0`;

  return {
    source: {
      // `course:` plus the version id, as the backend's course citations are:
      // the saved text, with no file actions and no fetch of the live page.
      documentId: `course:${version.id}`,
      vaultDocumentId: null,
      chunkId,
      fileName: title,
      filePath: '',
      mimeType: 'text/html',
      category: url ? 'web' : 'saved text',
      content: quote,
      excerpt: quote || undefined,
      webSnapshot: {
        url: url ?? '',
        title,
        text,
        fetchedAt: acquired,
        truncated: version.truncated,
      },
      score: 1,
      fileSizeBytes: 0,
      modifiedAt: acquired ?? new Date(0).toISOString(),
      citationId: reading.number,
      ...(reading.support
        ? {
            anchoredBy: [{ occurrence: 0, relation: reading.support.relation, anchors: reading.support.anchors }],
            anchorBase: 0,
          }
        : {}),
    },
    locator: quote ? { text: quote, chunkId } : null,
  };
}

/** A short stable key for a quote, so two quotes from one version are two citations. */
function quoteKey(quote: string): string {
  let hash = 0;
  for (let index = 0; index < quote.length; index += 1) {
    hash = (hash * 31 + quote.charCodeAt(index)) | 0;
  }
  return (hash >>> 0).toString(36);
}
