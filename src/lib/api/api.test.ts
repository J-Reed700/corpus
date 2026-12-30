import { afterEach, describe, expect, it, vi } from 'vitest';

import { isConflict, newId, unwrap } from '../contracts/apiResult';

describe('VaultAPI proxy', () => {
  afterEach(() => {
    vi.doUnmock('./apiClients');
    vi.resetModules();
  });

  it('loads only the invoked domain, recovers from chunk failures, and guards unknown keys', async () => {
    vi.resetModules();
    const ping = vi.fn().mockResolvedValue({ ok: true, data: 'pong' });
    const untouchedDomain = vi.fn().mockResolvedValue({});
    let shouldFail = true;
    const loadHealth = vi.fn(async () => {
      if (shouldFail) {
        throw new Error('chunk load failed');
      }
      return { ping };
    });

    vi.doMock('./apiClients', () => ({
      METHOD_TO_DOMAIN: new Map([
        ['ping', 'health'],
        ['heavyCall', 'learning'],
      ]),
      CLIENT_LOADERS: {
        health: loadHealth,
        learning: untouchedDomain,
      },
    }));

    const { VaultAPI } = await vi.importActual<typeof import('./api')>('./api');
    const proxy = VaultAPI as unknown as Record<PropertyKey, unknown>;

    expect(proxy.then).toBeUndefined();
    expect(proxy.$$typeof).toBeUndefined();
    expect(proxy.toJSON).toBeUndefined();
    expect(proxy[Symbol.toStringTag]).toBeUndefined();
    expect(String(VaultAPI)).toBe('[object Object]');
    expect(proxy.constructor).toBe(Object);
    expect('ping' in VaultAPI).toBe(true);
    expect('notARealCommand' in VaultAPI).toBe(false);

    const callPing = proxy.ping as () => Promise<unknown>;
    await expect(callPing()).rejects.toThrow('chunk load failed');
    expect(untouchedDomain).not.toHaveBeenCalled();

    shouldFail = false;
    await expect(callPing()).resolves.toEqual({ ok: true, data: 'pong' });
    expect(ping).toHaveBeenCalledTimes(1);
    expect(loadHealth).toHaveBeenCalledTimes(2);
    expect(untouchedDomain).not.toHaveBeenCalled();

    // Subsequent calls reuse the cached domain chunk.
    await expect(callPing()).resolves.toEqual({ ok: true, data: 'pong' });
    expect(loadHealth).toHaveBeenCalledTimes(2);

    // Missing keys fail with a clear error instead of TypeError on undefined.
    const missing = proxy.notARealCommand as () => Promise<unknown>;
    await expect(missing()).rejects.toThrow('Unknown VaultAPI method: "notARealCommand"');
  });
});

describe('unwrap', () => {
  it('returns the data of a successful result', () => {
    const data = { id: 'item-1' };
    expect(unwrap({ ok: true, data })).toBe(data);
  });

  it('throws the message of a failed result and keeps its details', () => {
    const details = { code: 'CONFLICT' } as never;
    let thrown: unknown;
    try {
      unwrap({ ok: false, error: 'Changed elsewhere.', details });
    } catch (error) {
      thrown = error;
    }
    expect(thrown).toBeInstanceOf(Error);
    expect((thrown as Error).message).toBe('Changed elsewhere.');
    expect(isConflict(thrown)).toBe(true);
  });

  it('reads the Specta result shape too', () => {
    expect(unwrap({ status: 'ok', data: [1, 2] })).toEqual([1, 2]);
    expect(() => unwrap({ status: 'error', error: { message: 'Not found' } })).toThrow('Not found');
  });

  it('keeps the code of a failed Wire.Result so a conflict is recognised', () => {
    let thrown: unknown;
    try {
      unwrap({ status: 'error', error: { code: 'CONFLICT', message: 'Stale.' } });
    } catch (cause) {
      thrown = cause;
    }
    expect((thrown as Error).message).toBe('Stale.');
    expect(isConflict(thrown)).toBe(true);
  });
});

describe('newId', () => {
  it('returns a UUID, different each time', () => {
    const first = newId();
    expect(first).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);
    expect(newId()).not.toBe(first);
  });

  describe('with no crypto', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('still returns a UUID-shaped id, different each time', () => {
      vi.stubGlobal('crypto', undefined);
      const first = newId();
      expect(first).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
      expect(newId()).not.toBe(first);
    });
  });
});

describe('isConflict', () => {
  it('is true only for the CONFLICT code in the error details', () => {
    expect(isConflict({ details: { code: 'CONFLICT' } })).toBe(true);
    expect(isConflict({ details: { code: 'NOT_FOUND' } })).toBe(false);
  });

  it('is true for an error that carries the code itself', () => {
    expect(isConflict(Object.assign(new Error('Stale.'), { code: 'CONFLICT' }))).toBe(true);
    expect(isConflict(Object.assign(new Error('Gone.'), { code: 'NOT_FOUND' }))).toBe(false);
  });

  it('does not read the message', () => {
    expect(isConflict(new Error('conflict: revision changed'))).toBe(false);
    expect(isConflict(null)).toBe(false);
    expect(isConflict('CONFLICT')).toBe(false);
  });
});
