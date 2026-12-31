import { displayHostname } from '@/shared/sources/libraryPaths';
import type { PassageLocator, SourceWithMetadata } from '@/types/domain/conversation';
import { mimeTypeForPath } from '@/utils/files/mimeTypes';
import { isCourseSource, isHttpUrl, isWebSource } from '@/utils/files/sourcePreview';

export interface ResolvedReaderTarget {
  source: SourceWithMetadata;
  locator: PassageLocator | null;
}

/** The ID when it names a vault document, else `null`: the prefixes mark IDs made up for the reader. */
export function realDocumentId(id: string | null | undefined): string | null {
  const trimmed = id?.trim();
  if (!trimmed || /^(?:web|course|source):/.test(trimmed)) return null;
  return trimmed;
}

/**
 * Returns the real vault document ID for a source, or `null` if the source has
 * only a synthetic identifier (`web:...`, `course:...`, raw file path, or
 * learning passage ID).
 */
export function resolveVaultDocumentId(source: SourceWithMetadata): string | null {
  if (source.vaultDocumentId !== undefined) {
    const trimmed = source.vaultDocumentId?.trim();
    return trimmed || null;
  }
  if (isWebSource(source) || isCourseSource(source)) return null;
  return realDocumentId(source.documentId);
}

export function resolveMimeType(fileType?: string | null, filePath?: string | null, category?: string | null): string {
  const raw = (fileType ?? '').trim().toLowerCase();
  if (raw.includes('/')) return raw;
  if (raw === 'web' || raw === 'web_article') return 'text/html';
  if (raw === 'text') return 'text/plain';
  const fromFileType = raw ? mimeTypeForPath(`file.${raw}`) : '';
  if (fromFileType) return fromFileType;
  const fromPath = filePath ? mimeTypeForPath(filePath) : '';
  if (fromPath) return fromPath;
  const cat = (category ?? '').trim().toLowerCase();
  if (cat.includes('web') || (filePath && isHttpUrl(filePath))) return 'text/html';
  return 'text/plain';
}

export function fileNameFromPathOrUrl(pathOrUrl: string, fallback = 'Untitled source'): string {
  const trimmed = pathOrUrl.trim();
  if (!trimmed) return fallback;
  if (isHttpUrl(trimmed)) {
    try {
      const parsed = new URL(trimmed);
      const lastSegment = parsed.pathname.split('/').filter(Boolean).pop();
      return lastSegment ? decodeURIComponent(lastSegment) : (displayHostname(trimmed) ?? parsed.hostname);
    } catch {
      return trimmed;
    }
  }
  const parts = trimmed.split(/[/\\]/).filter(Boolean);
  return parts[parts.length - 1] ?? fallback;
}
