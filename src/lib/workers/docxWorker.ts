import mammoth from 'mammoth';

export interface DocxWorkerRequest {
  id: number;
  arrayBuffer: ArrayBuffer;
}

export type DocxWorkerResponse =
  | { id: number; ok: true; html: string }
  | { id: number; ok: false; error: string };

interface DocxWorkerScope {
  onmessage: ((event: MessageEvent<DocxWorkerRequest>) => void) | null;
  postMessage(message: DocxWorkerResponse): void;
}

const workerScope = globalThis as unknown as DocxWorkerScope;

workerScope.onmessage = (event: MessageEvent<DocxWorkerRequest>) => {
  const { id, arrayBuffer } = event.data;
  void mammoth
    .convertToHtml({ arrayBuffer })
    .then((result: { value: string }) => {
      workerScope.postMessage({ id, ok: true, html: result.value });
    })
    .catch((error: unknown) => {
      workerScope.postMessage({
        id,
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      });
    });
};
