import type { ReactNode } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';

import { useFileBrowserStore } from '@/features/files/stores/fileBrowserStore';
import VaultAPI from '@/lib/api/api';
import { invalidateAfterLibraryMutation } from '@/shared/queryKeys/libraryKeys';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import { fetchLibraryDocuments, LIBRARY_DOCUMENTS_QUERY_KEY, useLibraryDocumentsQuery } from './useLibraryDocumentsQuery';

vi.mock('@/lib/api/api', () => ({ default: { listAllDocuments: vi.fn(), getFolderDocuments: vi.fn() } }));
vi.mock('@/features/files/hooks/useClustersQuery', () => ({ useClustersQuery: () => ({ data: [] }) }));

afterEach(() => { vi.useRealTimers(); vi.clearAllMocks(); useFileBrowserStore.getState().setScope({ kind: 'all' }); });

const imported: DocumentMetadata = {
  id: 'imported', fileName: 'TR83ICSI.pdf', filePath: '/library/TR83ICSI.pdf',
  fileType: 'pdf', category: 'document', language: 'en',
  modifiedAt: '2026-09-16', indexedAt: '2026-09-16', wordCount: 100,
  web: false, typeBucket: 'PDF',
};

it('asks for every document, with no limit', async () => {
  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [imported] });
  await expect(fetchLibraryDocuments()).resolves.toEqual([imported]);
  expect(VaultAPI.listAllDocuments).toHaveBeenCalledWith();
});

it('shows a completed import when returning to a still-fresh library cache', async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  client.setQueryData(LIBRARY_DOCUMENTS_QUERY_KEY, []);
  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [imported] });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useLibraryDocumentsQuery(), { wrapper });
  await waitFor(() => expect(hook.result.current.filteredDocuments).toEqual([imported]));
  hook.unmount();
  client.clear();
});

it('refreshes immediately on library invalidation without background polling', async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [] });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useLibraryDocumentsQuery(), { wrapper });
  await waitFor(() => expect(VaultAPI.listAllDocuments).toHaveBeenCalledTimes(1));

  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [imported] });
  await act(async () => { await invalidateAfterLibraryMutation(client); });
  await waitFor(() => expect(hook.result.current.filteredDocuments).toEqual([imported]));
  expect(VaultAPI.listAllDocuments).toHaveBeenCalledTimes(2);
  hook.unmount();
  client.clear();
});

it('shows the documents that came from the chosen folder, wherever the library keeps them', async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const other = { ...imported, id: 'other' };
  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [imported, other] });
  vi.mocked(VaultAPI.getFolderDocuments).mockResolvedValue({ ok: true, data: ['imported'] });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useLibraryDocumentsQuery(), { wrapper });
  await waitFor(() => expect(hook.result.current.filteredDocuments).toHaveLength(2));
  expect(VaultAPI.getFolderDocuments).not.toHaveBeenCalled();

  act(() => { useFileBrowserStore.getState().setScope({ kind: 'folder', path: '/home/ada/Notes' }); });
  await waitFor(() => expect(hook.result.current.filteredDocuments).toEqual([imported]));
  expect(VaultAPI.getFolderDocuments).toHaveBeenCalledWith('/home/ada/Notes');
  hook.unmount();
  client.clear();
});

it('says why a folder’s documents could not be read, and refresh retries it', async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.mocked(VaultAPI.listAllDocuments).mockResolvedValue({ ok: true, data: [imported] });
  vi.mocked(VaultAPI.getFolderDocuments).mockResolvedValueOnce({ ok: false, error: 'db locked' } as never);
  useFileBrowserStore.getState().setScope({ kind: 'folder', path: '/home/ada/Notes' });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useLibraryDocumentsQuery(), { wrapper });
  await waitFor(() => expect(hook.result.current.error).toBe('db locked'));

  vi.mocked(VaultAPI.getFolderDocuments).mockResolvedValueOnce({ ok: true, data: ['imported'] });
  await act(async () => { await hook.result.current.refreshFiles(); });
  await waitFor(() => {
    expect(hook.result.current.error).toBeNull();
    expect(hook.result.current.filteredDocuments).toEqual([imported]);
  });
  hook.unmount();
  client.clear();
});
