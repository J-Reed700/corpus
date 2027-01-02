import type { DocxWorkerRequest, DocxWorkerResponse } from './docxWorker';

interface PendingJob {
  resolve: (html: string) => void;
  reject: (error: Error) => void;
}

let workerInstance: Worker | null = null;
let workerUnavailable = false;
let nextRequestId = 1;
const pendingJobs = new Map<number, PendingJob>();

/**
 * Returns an ArrayBuffer covering only `bytes` with zero copy when the view
 * already spans its backing `ArrayBuffer`. Subarray slices into larger buffers
 * are copied tightly so mammoth never parses stray leading/trailing bytes.
 */
export function toTransferableArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  if (
    bytes.buffer instanceof ArrayBuffer
    && bytes.byteOffset === 0
    && bytes.byteLength === bytes.buffer.byteLength
  ) {
    return bytes.buffer;
  }
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy.buffer;
}

function rejectAllPending(reason: Error): void {
  const entries = [...pendingJobs.values()];
  pendingJobs.clear();
  for (const job of entries) {
    job.reject(reason);
  }
}

function disposeWorker(): void {
  if (workerInstance) {
    workerInstance.terminate();
    workerInstance = null;
  }
}

function getWorker(): Worker | null {
  if (workerUnavailable || typeof Worker === 'undefined') return null;
  if (workerInstance) return workerInstance;
  try {
    const worker = new Worker(new URL('./docxWorker.ts', import.meta.url), { type: 'module' });
    worker.onmessage = (event: MessageEvent<DocxWorkerResponse>) => {
      const response = event.data;
      const pending = pendingJobs.get(response.id);
      if (!pending) return;
      pendingJobs.delete(response.id);
      if (response.ok) {
        pending.resolve(response.html);
      } else {
        pending.reject(new Error(response.error));
      }
    };
    worker.onerror = (event: ErrorEvent) => {
      const message = event.message || 'DOCX worker crashed';
      disposeWorker();
      rejectAllPending(new Error(message));
    };
    workerInstance = worker;
    return worker;
  } catch {
    workerUnavailable = true;
    return null;
  }
}

async function convertOnMainThread(arrayBuffer: ArrayBuffer): Promise<string> {
  const mammoth = await import('mammoth');
  const result = await mammoth.convertToHtml({ arrayBuffer });
  return result.value;
}

/**
 * Converts raw DOCX bytes to HTML off the main thread using a Vite module
 * Worker with transferable ArrayBuffer ownership, falling back safely to the
 * main thread in environments without Web Workers (e.g., jsdom tests).
 */
export async function convertDocxToHtml(bytes: Uint8Array): Promise<string> {
  const arrayBuffer = toTransferableArrayBuffer(bytes);
  const worker = getWorker();
  if (!worker) {
    return convertOnMainThread(arrayBuffer);
  }

  return new Promise<string>((resolve, reject) => {
    const id = nextRequestId;
    nextRequestId += 1;
    pendingJobs.set(id, { resolve, reject });
    const message: DocxWorkerRequest = { id, arrayBuffer };
    try {
      worker.postMessage(message, [arrayBuffer]);
    } catch {
      pendingJobs.delete(id);
      workerUnavailable = true;
      disposeWorker();
      void convertOnMainThread(arrayBuffer).then(resolve, reject);
    }
  });
}

/** Test-only helper to clear the cached worker state between runs. */
export function resetDocxWorkerForTests(): void {
  disposeWorker();
  rejectAllPending(new Error('DOCX worker reset'));
  workerUnavailable = false;
  nextRequestId = 1;
}
