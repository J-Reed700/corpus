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

  it('fails fast on deterministic local SQLite and filesystem IPC errors', async () => {
    const deterministicCodes = [
      ErrorCode.NOT_FOUND,
      ErrorCode.FILE_NOT_FOUND,
      ErrorCode.FILE_READ_ERROR,
      ErrorCode.FILE_SYSTEM_ERROR,
      ErrorCode.DATABASE_ERROR,
      ErrorCode.PERMISSION_DENIED,
      ErrorCode.VALIDATION_ERROR,
      ErrorCode.INVALID_INPUT,
      ErrorCode.CANCELLED,
      ErrorCode.UNKNOWN,
    ];
    for (const code of deterministicCodes) {
      expect(shouldRetryQuery(0, new ApiRequestError({ code, message: 'local failure' }))).toBe(false);
    }
    expect(shouldRetryQuery(0, new Error('plain local error'))).toBe(false);
    expect(shouldRetryQuery(0, null)).toBe(false);

    const queryFn = vi.fn().mockRejectedValue(
      new ApiRequestError({ code: ErrorCode.FILE_NOT_FOUND, message: 'Missing file' }),
    );
    await expect(
      queryClient.fetchQuery({ queryKey: ['test', 'deterministic-fail-fast'], queryFn }),
    ).rejects.toThrow('Missing file');
    expect(queryFn).toHaveBeenCalledTimes(1);
  });

  it('retries only transient network and busy error codes up to 3 times', () => {
    const transientCodes = [
      ErrorCode.NETWORK_ERROR,
      ErrorCode.TIMEOUT,
      ErrorCode.RATE_LIMIT_EXCEEDED,
      ErrorCode.SERVICE_NOT_AVAILABLE,
      ErrorCode.DATABASE_BUSY,
    ];
    for (const code of transientCodes) {
      const err = new ApiRequestError({ code, message: 'transient' });
      expect(shouldRetryQuery(0, err)).toBe(true);
      expect(shouldRetryQuery(1, err)).toBe(true);
      expect(shouldRetryQuery(2, err)).toBe(true);
      expect(shouldRetryQuery(3, err)).toBe(false);
    }
    expect(shouldRetryQuery(0, { details: { code: ErrorCode.NETWORK_ERROR } })).toBe(true);
  });
});
