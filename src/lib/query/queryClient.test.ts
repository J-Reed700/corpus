import { onlineManager } from '@tanstack/react-query';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { ErrorCode } from '@/types/api/errorCodes';
import { ApiRequestError } from '@/types/api/result';
import { diagnostics } from '@/utils/diagnostics/diagnostics';

import { queryClient, shouldRetryQuery } from './queryClient';

describe('queryClient', () => {
  afterEach(() => {
    onlineManager.setOnline(true);
  });

  it('reads and writes while the computer is offline, since the data is local', async () => {
    onlineManager.setOnline(false);

    await expect(queryClient.fetchQuery({ queryKey: ['test', 'offline-read'], queryFn: () => Promise.resolve('read') })).resolves.toBe('read');
    const mutation = queryClient.getMutationCache().build(queryClient, { mutationFn: () => Promise.resolve('saved') });
    await expect(mutation.execute(undefined)).resolves.toBe('saved');
  });

  it('records failed background reads and saves in diagnostics', async () => {
    diagnostics.clear();
    await queryClient.fetchQuery({ queryKey: ['test', 'failing-read'], queryFn: async () => { throw new Error('read failed'); }, retry: false }).catch(() => undefined);
    await queryClient.getMutationCache().build(queryClient, { mutationFn: async () => { throw new Error('save failed'); } }).execute(undefined).catch(() => undefined);
    const recorded = diagnostics.getSnapshot().map((entry) => [entry.source, entry.message]);
    expect(recorded).toEqual(expect.arrayContaining([['Background query', 'read failed'], ['Save operation', 'save failed']]));
  });

  it('never retries a mutation by default', () => {
    expect(queryClient.getDefaultOptions().mutations?.retry).toBe(false);
    const retryDelay = queryClient.getDefaultOptions().queries?.retryDelay as (attempt: number) => number;
    expect([0, 1, 2, 10].map((attempt) => retryDelay(attempt))).toEqual([1000, 2000, 4000, 30000]);
  });

  it('shows a failure at once when asking again cannot change it', async () => {
    for (const code of [ErrorCode.NOT_FOUND, ErrorCode.FILE_NOT_FOUND, ErrorCode.PERMISSION_DENIED, ErrorCode.INVALID_INPUT, ErrorCode.CANCELLED]) {
      expect(shouldRetryQuery(0, new ApiRequestError({ code, message: 'final' }))).toBe(false);
    }

    const queryFn = vi.fn().mockRejectedValue(
      new ApiRequestError({ code: ErrorCode.FILE_NOT_FOUND, message: 'Missing file' }),
    );
    await expect(
      queryClient.fetchQuery({ queryKey: ['test', 'final-failure'], queryFn, retry: shouldRetryQuery }),
    ).rejects.toThrow('Missing file');
    expect(queryFn).toHaveBeenCalledTimes(1);
  });

  it('retries a failure that may pass, and one that does not say what it is, three times', () => {
    const passing = [ErrorCode.DATABASE_BUSY, ErrorCode.TIMEOUT, ErrorCode.NETWORK_ERROR, ErrorCode.UNKNOWN]
      .map((code) => new ApiRequestError({ code, message: 'busy' }));
    for (const error of [...passing, new Error('The library database is locked.')]) {
      expect([0, 1, 2, 3].map((failures) => shouldRetryQuery(failures, error))).toEqual([true, true, true, false]);
    }
  });
});
