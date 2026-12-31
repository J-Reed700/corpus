import type { ReactNode } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useFileBrowserStore } from '@/features/files/stores/fileBrowserStore';
import { deferred } from '@/tests/helpers/deferred';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import { useLibraryContentSearch } from './useLibraryContentSearch';

const h = vi.hoisted(() => ({
  readDocumentText: vi.fn(),
}));
vi.mock('@/features/files/hooks/useLibraryDocumentActions', () => ({ readDocumentText: h.readDocumentText }));

const BUCKETS: Record<string, string> = { md: 'Markdown', txt: 'Text' };

const doc = (id: string, fileName: string, fileType = 'md', extra: Partial<DocumentMetadata> = {}) =>
  ({
    id, fileName, filePath: `/notes/${fileName}`, fileType, category: 'document', modifiedAt: '1', indexedAt: '1',
    web: false, typeBucket: BUCKETS[fileType] ?? fileType.toUpperCase(), ...extra,
  }) as DocumentMetadata;

const texts: Record<string, string> = {
  '/notes/bread.md': 'Knead the DOUGH for ten minutes',
  '/notes/stew.md': 'Brown the onions first',
  '/notes/yeast.txt': 'Yeast eats sugar and makes dough rise',
};

const sortedMatches = (matches: Set<string>) => Array.from(matches).sort();

let client: QueryClient;
const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={client}>{children}</QueryClientProvider>
);

describe('useLibraryContentSearch', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    useFileBrowserStore.setState({ isContentSearchLoading: false });
    h.readDocumentText.mockImplementation(async (path: string) =>
      path in texts ? { ok: true, data: texts[path] } : { ok: false, error: 'unreadable' });
  });

  afterEach(() => {
    client.clear();
    vi.useRealTimers();
  });

  it('returns empty matches when the query is empty', () => {
    const { result } = renderHook(() => useLibraryContentSearch([doc('1', 'bread.md')], '  ', null), { wrapper });
    expect(result.current.contentSearchMatches.size).toBe(0);
    expect(result.current.isContentSearchLoading).toBe(false);
    expect(result.current.activeFilter).toBeNull();
  });

  it('reports no matches at once when every name already matches or cannot be read', () => {
    const { result } = renderHook(
      () => useLibraryContentSearch([doc('1', 'dough.md'), doc('2', 'photo.png', 'png')], 'dough', null),
      { wrapper },
    );
    expect(result.current.contentSearchMatches.size).toBe(0);
    expect(result.current.isContentSearchLoading).toBe(false);
    expect(h.readDocumentText).not.toHaveBeenCalled();
  });

  it('reads the text after a pause and reports the documents that mention the query', async () => {
    const docs = [doc('1', 'bread.md'), doc('2', 'stew.md'), doc('3', 'yeast.txt', 'txt'), doc('4', 'missing.md')];
    const { result } = renderHook(() => useLibraryContentSearch(docs, 'Dough', null), { wrapper });
    expect(h.readDocumentText).not.toHaveBeenCalled();
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(h.readDocumentText).toHaveBeenCalledTimes(4);
    expect(sortedMatches(result.current.contentSearchMatches)).toEqual(['1', '3']);
    expect(result.current.isContentSearchLoading).toBe(false);
  });

  it('searches only the active type facet', async () => {
    const docs = [doc('1', 'bread.md'), doc('3', 'yeast.txt', 'txt')];
    const { result } = renderHook(() => useLibraryContentSearch(docs, 'dough', ' TEXT '), { wrapper });
    expect(result.current.activeFilter).toBe('text');
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(h.readDocumentText).toHaveBeenCalledTimes(1);
    expect(sortedMatches(result.current.contentSearchMatches)).toEqual(['3']);
  });

  it('reads each unchanged document once across queries, and again after it changes', async () => {
    const bread = doc('1', 'bread.md');
    const { result, rerender } = renderHook(
      ({ docs, query }) => useLibraryContentSearch(docs, query, null),
      { initialProps: { docs: [bread], query: 'dough' }, wrapper },
    );
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    rerender({ docs: [bread], query: 'knead' });
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(h.readDocumentText).toHaveBeenCalledTimes(1);
    expect(sortedMatches(result.current.contentSearchMatches)).toEqual(['1']);
    // A cached miss is a miss.
    rerender({ docs: [bread], query: 'onions' });
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(sortedMatches(result.current.contentSearchMatches)).toEqual([]);
    rerender({ docs: [{ ...bread, modifiedAt: '2' }], query: 'onions' });
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(h.readDocumentText).toHaveBeenCalledTimes(2);
  });

  it('works through large libraries in batches', async () => {
    const docs = Array.from({ length: 14 }, (_v, i) => doc(String(i), `note-${i}.md`));
    h.readDocumentText.mockResolvedValue({ ok: true, data: 'mentions saffron' });
    const { result } = renderHook(() => useLibraryContentSearch(docs, 'saffron', null), { wrapper });
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(h.readDocumentText).toHaveBeenCalledTimes(14);
    expect(sortedMatches(result.current.contentSearchMatches)).toHaveLength(14);
  });

  it('drops a superseded search instead of reporting its matches', async () => {
    const slow = deferred<{ ok: true; data: string }>();
    h.readDocumentText.mockReturnValueOnce(slow.promise);
    const docs = [doc('1', 'bread.md'), ...Array.from({ length: 6 }, (_v, i) => doc(`x${i}`, `x${i}.md`))];
    const { result, rerender } = renderHook(
      ({ query }) => useLibraryContentSearch(docs, query, null),
      { initialProps: { query: 'dough' }, wrapper },
    );
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    expect(result.current.isContentSearchLoading).toBe(true);
    rerender({ query: '' });
    await act(async () => { slow.resolve({ ok: true, data: 'dough' }); await slow.promise; });
    expect(result.current.contentSearchMatches.size).toBe(0);
    expect(result.current.isContentSearchLoading).toBe(false);
  });

  it('cancels a pending search before it starts', async () => {
    const { rerender } = renderHook(
      ({ query }) => useLibraryContentSearch([doc('1', 'bread.md')], query, null),
      { initialProps: { query: 'dough' }, wrapper },
    );
    rerender({ query: '' });
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(h.readDocumentText).not.toHaveBeenCalled();
  });

  it('reports no matches when reading throws', async () => {
    h.readDocumentText.mockRejectedValueOnce(new Error('ipc down'));
    const { result } = renderHook(() => useLibraryContentSearch([doc('1', 'bread.md')], 'dough', null), { wrapper });
    await act(async () => { await vi.advanceTimersByTimeAsync(220); });
    await waitFor(() => expect(result.current.isContentSearchLoading).toBe(false));
    expect(result.current.contentSearchMatches.size).toBe(0);
  });
});
