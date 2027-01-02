import { rankFuzzyCandidates, type FuzzyMatchResult, type FuzzyRankRequest } from './fuzzyRank';

import type { WorkerRequestEnvelope, WorkerResponseEnvelope } from './workerClient';

const workerScope = globalThis as unknown as {
  onmessage: ((event: MessageEvent<WorkerRequestEnvelope<FuzzyRankRequest>>) => void) | null;
  postMessage: (message: WorkerResponseEnvelope<FuzzyMatchResult[]>) => void;
};

workerScope.onmessage = (event) => {
  const { id, payload } = event.data;
  try {
    const data = rankFuzzyCandidates(payload);
    workerScope.postMessage({ id, ok: true, data });
  } catch (error) {
    workerScope.postMessage({
      id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    });
  }
};
