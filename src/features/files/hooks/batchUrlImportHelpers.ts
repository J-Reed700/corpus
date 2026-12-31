import type { BatchImportItem } from '@/features/files/stores/batchUrlImportStore';
import type { BatchJobItem } from '@/types/api/batch';

export function formatInvokeError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) {
    return String((err as { message?: string }).message);
  }
  try {
    return JSON.stringify(err);
  } catch {
    return "Couldn't fetch preview";
  }
}

function isValidUrl(text: string): boolean {
  try {
    const url = new URL(text);
    return ['http:', 'https:'].includes(url.protocol);
  } catch {
    return false;
  }
}

function normalizeUrl(text: string): string | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  if (isValidUrl(trimmed)) return trimmed;
  if (/^[a-z0-9.-]+\.[a-z]{2,}/i.test(trimmed)) {
    const candidate = `https://${trimmed}`;
    return isValidUrl(candidate) ? candidate : null;
  }
  return null;
}

export function extractUrls(text: string): string[] {
  const lines = text.split('\n');
  const urls = new Set<string>();

  for (const line of lines) {
    const normalized = normalizeUrl(line);
    if (normalized) {
      urls.add(normalized);
    }
  }

  return Array.from(urls);
}

export function mapBackendItemUpdate(batchItem: BatchJobItem): Partial<BatchImportItem> | null {
  const itemStatus = (batchItem.status ?? '').toLowerCase();
  if (itemStatus === 'completed') {
    return { status: 'success', error: undefined };
  }
  if (itemStatus === 'failed') {
    return {
      status: 'error',
      error: batchItem.errorMessage ?? 'Import failed',
    };
  }
  if (itemStatus === 'cancelled' || itemStatus === 'canceled') {
    return { status: 'error', error: 'Import cancelled' };
  }
  if (itemStatus === 'processing' || itemStatus === 'running' || itemStatus === 'pending') {
    return { status: 'importing' };
  }
  return null;
}

export function hydrateItemsFromBackend(backendItems: BatchJobItem[]): {
  items: BatchImportItem[];
  urlText: string;
} {
  const hydrated: BatchImportItem[] = [];
  const seen = new Set<string>();

  for (const [index, entry] of backendItems.entries()) {
    const target = entry.target ?? entry.url ?? '';
    if (!target || seen.has(target)) continue;
    seen.add(target);
    const mapped = mapBackendItemUpdate(entry);
    hydrated.push({
      id: entry.itemId || `reattached-${index}-${target}`,
      url: target,
      status: mapped?.status ?? 'importing',
      error: mapped?.error,
      selected: true,
    });
  }

  return {
    items: hydrated,
    urlText: hydrated.map((item) => item.url).join('\n'),
  };
}
