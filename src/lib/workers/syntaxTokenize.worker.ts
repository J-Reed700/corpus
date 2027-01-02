import { tokenizeCode, type SyntaxTokenizeRequest, type SyntaxTokenizeResponse } from './syntaxTokenize';

import type { WorkerRequestEnvelope, WorkerResponseEnvelope } from './workerClient';

const workerScope = globalThis as unknown as {
  onmessage: ((event: MessageEvent<WorkerRequestEnvelope<SyntaxTokenizeRequest>>) => void) | null;
  postMessage: (message: WorkerResponseEnvelope<SyntaxTokenizeResponse>) => void;
};

workerScope.onmessage = (event) => {
  const { id, payload } = event.data;
  void tokenizeCode(payload).then(
    (data) => {
      workerScope.postMessage({ id, ok: true, data });
    },
    (error: unknown) => {
      workerScope.postMessage({
        id,
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      });
    },
  );
};
