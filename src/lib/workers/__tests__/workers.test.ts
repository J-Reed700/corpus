import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  createWorkerClient,
  rankFuzzyCandidates,
  rankFuzzyOffThread,
  scoreFuzzyMatch,
  tokenizeCode,
  tokenizeCodeOffThread,
} from '../index';

describe('createWorkerClient', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('degrades gracefully to main-thread fallback when Worker is undefined', async () => {
    vi.stubGlobal('Worker', undefined);
    const fallback = vi.fn((n: number) => n * 2);
    const client = createWorkerClient<number, number>({
      createWorker: () => {
        throw new Error('should not be called');
      },
      fallback,
    });

    await expect(client.call(21)).resolves.toBe(42);
    expect(fallback).toHaveBeenCalledWith(21);
    expect(client.isWorkerActive()).toBe(false);
  });

  it('dispatches RPC messages over a Worker and supports AbortSignal cancellation', async () => {
    class MockWorker {
      onmessage: ((event: MessageEvent) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminated = false;
      postMessage(data: { id: number; payload: string }) {
        queueMicrotask(() => {
          this.onmessage?.({
            data: { id: data.id, ok: true, data: data.payload.toUpperCase() },
          } as MessageEvent);
        });
      }
      terminate() {
        this.terminated = true;
      }
    }

    vi.stubGlobal('Worker', MockWorker);
    const instance = new MockWorker();
    const client = createWorkerClient<string, string>({
      createWorker: () => instance as unknown as Worker,
      fallback: (s) => s,
    });

    await expect(client.call('hello')).resolves.toBe('HELLO');
    expect(client.isWorkerActive()).toBe(true);

    const controller = new AbortController();
    controller.abort();
    await expect(client.call('aborted', controller.signal)).rejects.toThrow();

    client.terminate();
    expect(instance.terminated).toBe(true);
    expect(client.isWorkerActive()).toBe(false);
  });
});

describe('fuzzyRank', () => {
  it('ranks basename and path-segment matches above scattered subsequence matches', async () => {
    const results = await rankFuzzyOffThread({
      query: 'tv',
      candidates: [
        { id: '1', text: 'src/features/settings/components/AutoSaveToggle.tsx' },
        { id: '2', text: 'src/features/reading/components/viewers/TextViewer.tsx' },
        { id: '3', text: 'src/components/TiptapEditor/TiptapViewer.tsx' },
      ],
    });

    expect(results.map((r) => r.id).slice(0, 2)).toEqual(expect.arrayContaining(['2', '3']));
    expect(scoreFuzzyMatch('xyz', 'src/index.ts')).toBe(Number.NEGATIVE_INFINITY);
    expect(rankFuzzyCandidates({ query: '', candidates: [{ id: 'a', text: 'a.ts' }] })).toHaveLength(1);
  });
});

describe('syntaxTokenize', () => {
  it('tokenizes TypeScript with lazy Lezer grammars into per-line spans', async () => {
    const result = await tokenizeCode({
      code: 'const count = 42;\n// done',
      language: 'ts',
    });

    expect(result.languageId).toBe('typescript');
    expect(result.lines).toHaveLength(2);
    expect(result.lines[0]?.some((span) => span.text === 'const' && span.className === 'hljs-keyword')).toBe(true);
    expect(result.lines[1]?.some((span) => span.className === 'hljs-comment')).toBe(true);

    const plain = await tokenizeCodeOffThread({ code: 'hello\nworld', language: 'unknown-lang' });
    expect(plain.languageId).toBeNull();
    expect(plain.lines).toEqual([[{ text: 'hello' }], [{ text: 'world' }]]);
  });
});
