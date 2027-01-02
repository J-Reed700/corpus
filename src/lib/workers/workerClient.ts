export interface WorkerRequestEnvelope<TRequest> {
  id: number;
  payload: TRequest;
}

export type WorkerResponseEnvelope<TResponse> =
  | { id: number; ok: true; data: TResponse }
  | { id: number; ok: false; error: string };

export interface WorkerClientOptions<TRequest, TResponse> {
  /** Factory that constructs the dedicated Web Worker instance. */
  createWorker: () => Worker;
  /** Main-thread fallback used when `Worker` is unavailable (JSDOM/SSR/CSP). */
  fallback: (request: TRequest) => Promise<TResponse> | TResponse;
}

export interface WorkerClient<TRequest, TResponse> {
  call: (request: TRequest, signal?: AbortSignal) => Promise<TResponse>;
  terminate: () => void;
  isWorkerActive: () => boolean;
}

interface PendingCall<TResponse> {
  resolve: (value: TResponse) => void;
  reject: (reason: unknown) => void;
  cleanupAbort?: () => void;
}

function createAbortError(): Error {
  if (typeof DOMException !== 'undefined') {
    return new DOMException('The operation was aborted.', 'AbortError');
  }
  const error = new Error('The operation was aborted.');
  error.name = 'AbortError';
  return error;
}

/**
 * Typed RPC client for a dedicated Web Worker with automatic, transparent
 * degradation to an in-process fallback when `Worker` is unavailable (e.g.
 * JSDOM/Vitest or restricted webviews) or fails to initialize.
 */
export function createWorkerClient<TRequest, TResponse>(
  options: WorkerClientOptions<TRequest, TResponse>,
): WorkerClient<TRequest, TResponse> {
  const { createWorker, fallback } = options;
  let worker: Worker | null = null;
  let workerUnavailable = false;
  let nextId = 1;
  const pending = new Map<number, PendingCall<TResponse>>();

  const rejectAllPending = (reason: unknown) => {
    for (const entry of pending.values()) {
      entry.cleanupAbort?.();
      entry.reject(reason);
    }
    pending.clear();
  };

  const ensureWorker = (): Worker | null => {
    if (workerUnavailable || typeof Worker === 'undefined') {
      return null;
    }
    if (worker) return worker;
    try {
      const instance = createWorker();
      instance.onmessage = (event: MessageEvent<WorkerResponseEnvelope<TResponse>>) => {
        const message = event.data;
        if (!message || typeof message.id !== 'number') return;
        const entry = pending.get(message.id);
        if (!entry) return;
        pending.delete(message.id);
        entry.cleanupAbort?.();
        if (message.ok) {
          entry.resolve(message.data);
        } else {
          entry.reject(new Error(message.error || 'Worker task failed'));
        }
      };
      instance.onerror = (event: ErrorEvent) => {
        workerUnavailable = true;
        const failed = worker;
        worker = null;
        failed?.terminate();
        rejectAllPending(new Error(event.message || 'Worker crashed'));
      };
      worker = instance;
      return worker;
    } catch {
      workerUnavailable = true;
      return null;
    }
  };

  const call = (request: TRequest, signal?: AbortSignal): Promise<TResponse> => {
    if (signal?.aborted) {
      return Promise.reject(createAbortError());
    }

    const activeWorker = ensureWorker();
    if (!activeWorker) {
      return Promise.resolve().then(() => {
        if (signal?.aborted) throw createAbortError();
        return fallback(request);
      });
    }

    const id = nextId;
    nextId += 1;

    return new Promise<TResponse>((resolve, reject) => {
      const entry: PendingCall<TResponse> = { resolve, reject };
      if (signal) {
        const onAbort = () => {
          if (pending.delete(id)) {
            reject(createAbortError());
          }
        };
        signal.addEventListener('abort', onAbort, { once: true });
        entry.cleanupAbort = () => signal.removeEventListener('abort', onAbort);
      }
      pending.set(id, entry);
      try {
        const envelope: WorkerRequestEnvelope<TRequest> = { id, payload: request };
        activeWorker.postMessage(envelope);
      } catch {
        pending.delete(id);
        entry.cleanupAbort?.();
        workerUnavailable = true;
        activeWorker.terminate();
        if (worker === activeWorker) worker = null;
        void Promise.resolve(fallback(request)).then(resolve, reject);
      }
    });
  };

  const terminate = () => {
    if (worker) {
      worker.terminate();
      worker = null;
    }
    rejectAllPending(createAbortError());
  };

  const isWorkerActive = () => worker !== null;

  return { call, terminate, isWorkerActive };
}
