export interface FuzzyPathMatch {
  path: string;
  score: number;
  /** Character indices in `path` that matched the query, for highlighting. */
  indices: number[];
}

const isSeparator = (ch: string) => ch === '/' || ch === '\\' || ch === '.' || ch === '_' || ch === '-';
const isUpper = (ch: string) => ch >= 'A' && ch <= 'Z';
const isLower = (ch: string) => ch >= 'a' && ch <= 'z';

/**
 * Path-segment boundary-weighted fuzzy matcher for Quick Open (`⌘P`).
 *
 * Prioritizes:
 * - Basename matches over directory-only matches
 * - Path-segment boundary starts (after `/`, `.`, `_`, `-`, or camelCase humps)
 * - Consecutive character runs & prefix matches
 * - Shorter paths when scores tie
 */
export function scoreFuzzyPath(path: string, query: string): FuzzyPathMatch | null {
  const needle = query.trim().toLowerCase();
  if (!needle) return { path, score: 0, indices: [] };

  const lower = path.toLowerCase();
  const lastSlash = path.lastIndexOf('/');
  const basenameStart = lastSlash + 1;

  // Quick subsequence check + greedy boundary-preferring DP-lite pass.
  const indices: number[] = [];
  let searchFrom = 0;
  for (let q = 0; q < needle.length; q += 1) {
    const target = needle[q]!;
    // Prefer matching inside basename or at a segment boundary when multiple positions exist.
    let bestPos = -1;
    let bestPriority = -1;
    for (let i = searchFrom; i < lower.length; i += 1) {
      if (lower[i] !== target) continue;
      const isConsecutive = indices.length > 0 && i === (indices[indices.length - 1] ?? -2) + 1;
      const atBoundary =
        i === 0 ||
        isSeparator(path[i - 1] ?? '') ||
        (isUpper(path[i] ?? '') && isLower(path[i - 1] ?? ''));
      const inBasename = i >= basenameStart;
      const priority =
        (isConsecutive ? 8 : 0) +
        (inBasename && atBoundary ? 6 : 0) +
        (inBasename ? 4 : 0) +
        (atBoundary ? 3 : 0) +
        (i === basenameStart ? 5 : 0);

      if (bestPos === -1 || priority > bestPriority) {
        bestPos = i;
        bestPriority = priority;
        if (priority >= 14) break;
      }
    }
    if (bestPos === -1) return null;
    indices.push(bestPos);
    searchFrom = bestPos + 1;
  }

  let score = 0;
  let consecutive = 0;
  let basenameHits = 0;

  for (let k = 0; k < indices.length; k += 1) {
    const pos = indices[k]!;
    const prev = k > 0 ? indices[k - 1]! : -2;
    const inBasename = pos >= basenameStart;
    if (inBasename) basenameHits += 1;

    if (pos === prev + 1) {
      consecutive += 1;
      score += 12 + consecutive * 4;
    } else {
      consecutive = 0;
      if (prev >= 0) score -= Math.min(8, Math.floor((pos - prev - 1) * 0.5));
    }

    if (pos === basenameStart) score += 28;
    else if (pos === 0) score += 18;
    else if (isSeparator(path[pos - 1] ?? '')) score += 20;
    else if (isUpper(path[pos] ?? '') && isLower(path[pos - 1] ?? '')) score += 16;

    if (inBasename) score += 10;
  }

  // Exact basename prefix/full-match bonus.
  const basename = lower.slice(basenameStart);
  if (basename === needle) score += 120;
  else if (basename.startsWith(needle)) score += 60;
  else if (basenameHits === needle.length) score += 24;

  // Mild preference for shallower / shorter paths on ties.
  score -= path.length * 0.15;

  return { path, score, indices };
}

/**
 * Scores and sorts all matching paths without imposing any arbitrary file count cap.
 */
export function filterFuzzyPaths(
  paths: readonly string[],
  query: string,
  recentOrder?: ReadonlyMap<string, number>,
): FuzzyPathMatch[] {
  const trimmed = query.trim();
  if (!trimmed) {
    return [...paths]
      .sort((a, b) => {
        const ra = recentOrder?.get(a) ?? Number.POSITIVE_INFINITY;
        const rb = recentOrder?.get(b) ?? Number.POSITIVE_INFINITY;
        if (ra !== rb) return ra - rb;
        return a.localeCompare(b);
      })
      .map((path) => ({ path, score: 0, indices: [] }));
  }

  const matched: FuzzyPathMatch[] = [];
  for (const path of paths) {
    const hit = scoreFuzzyPath(path, trimmed);
    if (hit) {
      const recencyBoost = recentOrder?.has(path) ? Math.max(0, 12 - (recentOrder.get(path) ?? 12)) : 0;
      matched.push({ ...hit, score: hit.score + recencyBoost });
    }
  }

  matched.sort((a, b) => b.score - a.score || a.path.length - b.path.length || a.path.localeCompare(b.path));
  return matched;
}
