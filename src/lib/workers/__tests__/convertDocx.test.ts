import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  convertDocxToHtml,
  resetDocxWorkerForTests,
  toTransferableArrayBuffer,
} from '../convertDocx';

import type { DocxWorkerRequest, DocxWorkerResponse } from '../docxWorker';

const mammothMock = vi.hoisted(() => ({
  convertToHtml: vi.fn(),
}));
vi.mock('mammoth', () => ({ convertToHtml: mammothMock.convertToHtml }));

describe('toTransferableArrayBuffer', () => {
  it('returns the underlying ArrayBuffer without copying when the view spans the full buffer', () => {
    const bytes = new Uint8Array([10, 20, 30, 40]);
    const buffer = toTransferableArrayBuffer(bytes);
    expect(buffer).toBe(bytes.buffer);
  });

  it('copies only the viewed slice when byteOffset or byteLength is a subset', () => {
    const backing = new Uint8Array([9, 9, 1, 2, 3, 9]);
    const view = backing.subarray(2, 5);
    const buffer = toTransferableArrayBuffer(view);
    expect(buffer).not.toBe(backing.buffer);
    expect([...new Uint8Array(buffer)]).toEqual([1, 2, 3]);
  });
});

describe('convertDocxToHtml', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetDocxWorkerForTests();
  });

  afterEach(() => {
    resetDocxWorkerForTests();
    vi.unstubAllGlobals();
  });

  it('falls back to main-thread mammoth when Web Workers are unavailable (jsdom)', async () => {
    vi.stubGlobal('Worker', undefined);
    mammothMock.convertToHtml.mockResolvedValue({ value: '<p>Fallback HTML</p>' });
    const bytes = new Uint8Array([1, 2, 3]);

    const html = await convertDocxToHtml(bytes);
    expect(html).toBe('<p>Fallback HTML</p>');
    expect(mammothMock.convertToHtml).toHaveBeenCalledWith({ arrayBuffer: bytes.buffer });
  });

  it('offloads conversion to a module Worker with transferable ArrayBuffer ownership', async () => {
    const posted: Array<{ message: DocxWorkerRequest; transfer: Transferable[] }> = [];
    class FakeWorker {
      onmessage: ((event: MessageEvent<DocxWorkerResponse>) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminate = vi.fn();

      postMessage(message: DocxWorkerRequest, transfer: Transferable[]) {
        posted.push({ message, transfer });
        queueMicrotask(() => {
          this.onmessage?.({
            data: { id: message.id, ok: true, html: `<p>Worker ${message.id}</p>` },
          } as MessageEvent<DocxWorkerResponse>);
        });
      }
    }
    vi.stubGlobal('Worker', FakeWorker);

    const a = new Uint8Array([1, 2]);
    const b = new Uint8Array([3, 4]);
    const [htmlA, htmlB] = await Promise.all([convertDocxToHtml(a), convertDocxToHtml(b)]);

    expect(htmlA).toBe('<p>Worker 1</p>');
    expect(htmlB).toBe('<p>Worker 2</p>');
    expect(posted).toHaveLength(2);
    expect(posted[0]?.transfer).toEqual([a.buffer]);
    expect(posted[1]?.transfer).toEqual([b.buffer]);
    expect(mammothMock.convertToHtml).not.toHaveBeenCalled();
  });

  it('propagates worker conversion errors and recovers after worker crashes', async () => {
    let instanceCount = 0;
    class FailingThenHealthyWorker {
      onmessage: ((event: MessageEvent<DocxWorkerResponse>) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminate = vi.fn();
      private readonly instanceId: number;

      constructor() {
        instanceCount += 1;
        this.instanceId = instanceCount;
      }

      postMessage(message: DocxWorkerRequest) {
        queueMicrotask(() => {
          if (this.instanceId === 1) {
            this.onerror?.({ message: 'worker crashed' } as ErrorEvent);
          } else {
            this.onmessage?.({
              data: { id: message.id, ok: true, html: '<p>Recovered</p>' },
            } as MessageEvent<DocxWorkerResponse>);
          }
        });
      }
    }
    vi.stubGlobal('Worker', FailingThenHealthyWorker);

    await expect(convertDocxToHtml(new Uint8Array([1]))).rejects.toThrow('worker crashed');
    await expect(convertDocxToHtml(new Uint8Array([2]))).resolves.toBe('<p>Recovered</p>');
    expect(instanceCount).toBe(2);
  });
});
