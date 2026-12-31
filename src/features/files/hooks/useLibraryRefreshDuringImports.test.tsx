import type { ReactNode } from 'react';

import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
import { listen } from '@tauri-apps/api/event';
import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { JobDto } from '@/lib/bindings';
import { LIBRARY_DOCUMENTS_QUERY_KEY, SPACES_ROOT_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';
import { jobFixture } from '@/tests/fixtures/jobs';
import { deferred } from '@/tests/helpers/deferred';

import { useLibraryRefreshDuringImports } from './useLibraryRefreshDuringImports';

vi.mock('@/lib/api/api', () => ({ default: {}, VaultAPI: {} }));

const readDocuments = vi.fn<() => Promise<string[]>>();
let client: QueryClient;
let publish: (job: JobDto) => void;
const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;

async function openLibrary() {
  const view = renderHook(() => {
    useLibraryRefreshDuringImports();
    return useQuery({ queryKey: LIBRARY_DOCUMENTS_QUERY_KEY, queryFn: readDocuments });
  }, { wrapper });
  await waitFor(() => expect(view.result.current.data).toEqual([]));
  return view;
}

describe('useLibraryRefreshDuringImports', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    readDocuments.mockReset().mockResolvedValue([]);
    vi.mocked(listen).mockImplementationOnce(async (_name, handler) => {
      publish = (payload) => act(() => handler({ event: 'jobs://status', id: 1, payload } as never));
      return () => undefined;
    });
  });

  it('shows documents as an import adds them, one read at a time', async () => {
    const { result } = await openLibrary();
    const slow = deferred<string[]>();
    readDocuments.mockReturnValueOnce(slow.promise).mockResolvedValue(['a', 'b', 'c']);

    publish(jobFixture({ progressCurrent: 1 }));
    publish(jobFixture({ progressCurrent: 2 }));
    publish(jobFixture({ progressCurrent: 3 }));
    expect(readDocuments).toHaveBeenCalledTimes(2);

    await act(async () => { slow.resolve(['a']); await slow.promise; });
    await waitFor(() => expect(result.current.data).toEqual(['a', 'b', 'c']));
    expect(readDocuments).toHaveBeenCalledTimes(3);
  });

  it('refreshes the library and spaces when a web import is cancelled', async () => {
    const { result } = await openLibrary();
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    readDocuments.mockResolvedValue(['kept']);
    publish(jobFixture({ kind: 'batch.url_import', status: 'cancelled' }));
    await waitFor(() => expect(result.current.data).toEqual(['kept']));
    expect(invalidate).toHaveBeenCalledWith({ queryKey: SPACES_ROOT_QUERY_KEY });
  });

  it('leaves the library alone for other jobs', async () => {
    await openLibrary();
    publish(jobFixture({ kind: 'learning.practice_build', status: 'completed' }));
    expect(readDocuments).toHaveBeenCalledTimes(1);
  });
});
