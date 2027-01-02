import { createWorkerClient } from './workerClient';

export interface FuzzyCandidate {
  id: string;
  text: string;
}

export interface FuzzyMatchResult {
  id: string;
  text: string;
  score: number;
}

export interface FuzzyRankRequest {
  query: string;
  candidates: readonly FuzzyCandidate[];
}

const SEPARATOR_CHARS = new Set(['/', '\\', '_', '-', '.', ' ']);

function isUpperAscii(code: number): boolean {
  return code >= 65 && code <= 90;
}

function isLowerAscii(code: number): boolean {
  return code >= 97 && code <= 122;
}

/**
 * Scores a single candidate string against a search query using path-segment,
 * camelCase, consecutive-run, and basename weighting. Returns `-Infinity` when
 * the query is not a subsequence of `candidate`.
 */
export function scoreFuzzyMatch(query: string, candidate: string): number {
  const q = query.trim();
  if (!q) return 0;

  const qLower = q.toLowerCase();
  const cLower = candidate.toLowerCase();
  const qLen = qLower.length;
  const cLen = cLower.length;
  if (qLen > cLen) return Number.NEGATIVE_INFINITY;

  const lastSlash = Math.max(candidate.lastIndexOf('/'), candidate.lastIndexOf('\\'));
  const basenameStart = lastSlash + 1;

  let score = 0;
  let qIdx = 0;
  let prevMatchIdx = -2;
  let consecutive = 0;

  for (let cIdx = 0; cIdx < cLen && qIdx < qLen; cIdx += 1) {
    if (cLower.charCodeAt(cIdx) !== qLower.charCodeAt(qIdx)) continue;

    let charScore = 10;

    // Exact case bonus.
    if (candidate.charCodeAt(cIdx) === q.charCodeAt(qIdx)) {
      charScore += 1;
    }

    // Start of string or start of path segment / word boundary.
    if (cIdx === 0) {
      charScore += 24;
    } else if (cIdx === basenameStart) {
      charScore += 28;
    } else {
      const prevChar = candidate[cIdx - 1]!;
      if (SEPARATOR_CHARS.has(prevChar)) {
        charScore += 18;
      } else if (
        isUpperAscii(candidate.charCodeAt(cIdx))
        && isLowerAscii(candidate.charCodeAt(cIdx - 1))
      ) {
        charScore += 14;
      }
    }

    // Consecutive match run bonus.
    if (cIdx === prevMatchIdx + 1) {
      consecutive += 1;
      charScore += Math.min(consecutive * 8, 32);
    } else {
      consecutive = 0;
      if (prevMatchIdx >= 0) {
        charScore -= Math.min(cIdx - prevMatchIdx - 1, 12);
      }
    }

    // Prefer matches inside the file basename.
    if (cIdx >= basenameStart) {
      charScore += 6;
    }

    score += charScore;
    prevMatchIdx = cIdx;
    qIdx += 1;
  }

  if (qIdx < qLen) return Number.NEGATIVE_INFINITY;

  // Prefer exact basename matches and shorter paths on tie.
  if (cLower.slice(basenameStart) === qLower) {
    score += 40;
  } else if (cLower.slice(basenameStart).startsWith(qLower)) {
    score += 20;
  }

  score -= (cLen - qLen) * 0.25;
  return score;
}

/**
 * Filters and ranks all matching candidates by descending fuzzy score.
 * Imposes zero arbitrary candidate caps.
 */
export function rankFuzzyCandidates(request: FuzzyRankRequest): FuzzyMatchResult[] {
  const { query, candidates } = request;
  const trimmed = query.trim();
  if (!trimmed) {
    return candidates.map((candidate) => ({
      id: candidate.id,
      text: candidate.text,
      score: 0,
    }));
  }

  const matched: FuzzyMatchResult[] = [];
  for (let i = 0; i < candidates.length; i += 1) {
    const candidate = candidates[i]!;
    const score = scoreFuzzyMatch(trimmed, candidate.text);
    if (score > Number.NEGATIVE_INFINITY) {
      matched.push({ id: candidate.id, text: candidate.text, score });
    }
  }

  matched.sort((a, b) => (b.score - a.score) || (a.text.length - b.text.length) || a.text.localeCompare(b.text));
  return matched;
}

const fuzzyWorkerClient = createWorkerClient<FuzzyRankRequest, FuzzyMatchResult[]>({
  createWorker: () => new Worker(new URL('./fuzzyRank.worker.ts', import.meta.url), { type: 'module' }),
  fallback: rankFuzzyCandidates,
});

/**
 * Runs fuzzy ranking off the main thread in a dedicated Web Worker when
 * supported, transparently falling back to in-process execution in JSDOM/tests.
 */
export function rankFuzzyOffThread(
  request: FuzzyRankRequest,
  signal?: AbortSignal,
): Promise<FuzzyMatchResult[]> {
  return fuzzyWorkerClient.call(request, signal);
}

export function terminateFuzzyWorker(): void {
  fuzzyWorkerClient.terminate();
}
