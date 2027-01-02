/**
 * Boundary-weighted fuzzy matching + half-life frecency ranking for the
 * Command Palette (`⌘K`).
 *
 * Scoring priority (highest to lowest):
 * 1. Exact equality
 * 2. Exact prefix
 * 3. Word / camelCase / path-segment boundary hits
 * 4. Acronym match (every query char hits a boundary)
 * 5. Consecutive character runs
 * 6. Ordered subsequence (shorter targets and tighter spans win ties)
 */

export interface FuzzyMatch {
  /** Composite relevance score (> 0 when matched). */
  score: number;
  /** Matched character indices in the primary label (empty when matched only via keywords). */
  indices: number[];
}

export interface FrecencyEntry {
  count: number;
  lastUsedAt: number;
}

export type FrecencyMap = Record<string, FrecencyEntry>;

const FRECENCY_STORAGE_KEY = 'sourcework.palette.frecency.v1';
/** 7-day half-life: an execution from a week ago counts as half of a fresh one. */
const HALF_LIFE_MS = 7 * 24 * 60 * 60 * 1000;
/**
 * Maximum frecency boost added on top of fuzzy match scores.
 * Kept below the gap between exact-prefix (+120) and loose-subsequence (+15)
 * so frequently used items rise among peers without hijacking exact prefixes.
 */
const MAX_FRECENCY_BONUS = 42;
/** Cap stored keys so localStorage stays compact over years of use. */
const MAX_STORED_ENTRIES = 200;

const SEPARATORS = new Set([' ', '-', '_', '/', '\\', '.', ':', '(', ')', '[', ']']);

function isUpperAscii(code: number): boolean {
  return code >= 65 && code <= 90;
}

function isLowerAscii(code: number): boolean {
  return code >= 97 && code <= 122;
}

function isBoundary(text: string, index: number): boolean {
  if (index === 0) return true;
  const prev = text[index - 1];
  if (SEPARATORS.has(prev)) return true;
  const prevCode = text.charCodeAt(index - 1);
  const currCode = text.charCodeAt(index);
  // camelCase transition: e.g. `clearCache` -> `C`
  if (isLowerAscii(prevCode) && isUpperAscii(currCode)) return true;
  return false;
}

/**
 * Scores a single candidate string against a normalized lowercase query.
 * Uses dynamic programming over query positions so boundary-aligned matches
 * beat earlier non-boundary occurrences (e.g. "cs" in "Clear search" matches
 * indices [0, 6] instead of [0, 4]).
 */
export function fuzzyScoreText(rawQuery: string, text: string): FuzzyMatch | null {
  const query = rawQuery.trim().toLowerCase();
  if (!query) return { score: 0, indices: [] };
  if (!text) return null;

  const lower = text.toLowerCase();
  const qLen = query.length;
  const tLen = lower.length;
  if (qLen > tLen) return null;

  // Fast subsequence existence check before DP.
  let scan = 0;
  for (let i = 0; i < tLen && scan < qLen; i += 1) {
    if (lower[i] === query[scan]) scan += 1;
  }
  if (scan < qLen) return null;

  // Exact match / exact prefix shortcuts with full indices.
  if (lower === query) {
    const indices = Array.from({ length: qLen }, (_, i) => i);
    return { score: 260 + qLen * 6, indices };
  }
  if (lower.startsWith(query)) {
    const indices = Array.from({ length: qLen }, (_, i) => i);
    const lengthBonus = Math.max(0, 18 - Math.floor((tLen - qLen) * 0.4));
    return { score: 190 + qLen * 5 + lengthBonus, indices };
  }

  // Boundary flags precomputed once for the candidate string.
  const boundaries = new Uint8Array(tLen);
  for (let j = 0; j < tLen; j += 1) {
    if (isBoundary(text, j)) boundaries[j] = 1;
  }

  // DP tables:
  // best[i][j] = best score matching query[0..i] with query[i] placed at text[j]
  // run[i][j]  = consecutive match length ending at (i, j)
  // prev[i][j] = text index chosen for query[i - 1]
  const NEG = -1e9;
  const stride = tLen;
  const best = new Float64Array(qLen * stride).fill(NEG);
  const run = new Int16Array(qLen * stride);
  const prevIdx = new Int16Array(qLen * stride).fill(-1);

  for (let j = 0; j < tLen; j += 1) {
    if (lower[j] !== query[0]) continue;
    let s = 12;
    if (j === 0) s += 28;
    else if (boundaries[j]) s += 22;
    else s -= Math.min(10, j * 0.5);
    best[j] = s;
    run[j] = 1;
  }

  for (let i = 1; i < qLen; i += 1) {
    const row = i * stride;
    const prevRow = (i - 1) * stride;
    const ch = query[i];

    // Track the best non-consecutive predecessor to keep DP O(qLen * tLen).
    let bestPriorScore = NEG;
    let bestPriorIndex = -1;

    for (let j = i; j < tLen; j += 1) {
      const priorIdx = j - 1;
      const priorScore = best[prevRow + priorIdx];
      if (priorScore > bestPriorScore) {
        bestPriorScore = priorScore;
        bestPriorIndex = priorIdx;
      }

      if (lower[j] !== ch) continue;

      let chosenScore = NEG;
      let chosenPrev = -1;
      let chosenRun = 1;

      // Option 1: consecutive match from j - 1
      if (priorScore > NEG / 2) {
        const nextRun = run[prevRow + priorIdx] + 1;
        const consecutiveBonus = 16 + Math.min(nextRun, 6) * 3;
        const boundaryBonus = boundaries[j] ? 10 : 0;
        const score = priorScore + 10 + consecutiveBonus + boundaryBonus;
        chosenScore = score;
        chosenPrev = priorIdx;
        chosenRun = nextRun;
      }

      // Option 2: jumped from best earlier position
      if (bestPriorIndex !== -1 && bestPriorIndex !== priorIdx && bestPriorScore > NEG / 2) {
        const gap = j - bestPriorIndex - 1;
        const boundaryBonus = boundaries[j] ? 24 : 0;
        const gapPenalty = Math.min(18, gap * 1.25);
        const score = bestPriorScore + 10 + boundaryBonus - gapPenalty;
        if (score > chosenScore) {
          chosenScore = score;
          chosenPrev = bestPriorIndex;
          chosenRun = 1;
        }
      }

      if (chosenScore > NEG / 2) {
        best[row + j] = chosenScore;
        prevIdx[row + j] = chosenPrev;
        run[row + j] = chosenRun;
      }
    }
  }

  const lastRow = (qLen - 1) * stride;
  let endScore = NEG;
  let endIndex = -1;
  for (let j = qLen - 1; j < tLen; j += 1) {
    if (best[lastRow + j] > endScore) {
      endScore = best[lastRow + j];
      endIndex = j;
    }
  }

  if (endIndex === -1) return null;

  const indices = new Array<number>(qLen);
  let cursor = endIndex;
  for (let i = qLen - 1; i >= 0; i -= 1) {
    indices[i] = cursor;
    cursor = prevIdx[i * stride + cursor];
  }

  // Acronym bonus: every matched character falls on a word/camelCase/path boundary.
  const isAcronym = qLen >= 2 && indices.every((idx) => boundaries[idx] === 1);
  if (isAcronym) {
    endScore += 34;
  }

  // Prefer tighter spans and shorter targets on ties.
  const span = indices[qLen - 1] - indices[0] + 1;
  const compactness = Math.max(0, 12 - (span - qLen) * 0.6);
  const brevity = Math.max(0, 10 - (tLen - qLen) * 0.2);

  return {
    score: Math.max(1, endScore + compactness + brevity),
    indices,
  };
}

/**
 * Scores a palette entry against its primary `label`, optional `description`,
 * and optional `keywords`. Primary label hits outrank keyword-only hits.
 */
export function fuzzyScoreEntry(
  rawQuery: string,
  label: string,
  keywords?: readonly string[],
  description?: string,
): FuzzyMatch | null {
  const query = rawQuery.trim();
  if (!query) return { score: 0, indices: [] };

  let best = fuzzyScoreText(query, label);

  if (keywords && keywords.length > 0) {
    for (const kw of keywords) {
      const m = fuzzyScoreText(query, kw);
      if (m) {
        const discounted = m.score * 0.78;
        if (!best || discounted > best.score) {
          best = { score: discounted, indices: [] };
        }
      }
    }
  }

  if (description) {
    const m = fuzzyScoreText(query, description);
    if (m) {
      const discounted = m.score * 0.62;
      if (!best || discounted > best.score) {
        best = { score: discounted, indices: [] };
      }
    }
  }

  return best;
}

export function readFrecency(): FrecencyMap {
  if (typeof localStorage === 'undefined') return {};
  try {
    const raw = localStorage.getItem(FRECENCY_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    const result: FrecencyMap = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (
        value &&
        typeof value === 'object' &&
        typeof (value as FrecencyEntry).count === 'number' &&
        Number.isFinite((value as FrecencyEntry).count) &&
        typeof (value as FrecencyEntry).lastUsedAt === 'number' &&
        Number.isFinite((value as FrecencyEntry).lastUsedAt)
      ) {
        result[key] = {
          count: (value as FrecencyEntry).count,
          lastUsedAt: (value as FrecencyEntry).lastUsedAt,
        };
      }
    }
    return result;
  } catch {
    return {};
  }
}

function writeFrecency(map: FrecencyMap): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(FRECENCY_STORAGE_KEY, JSON.stringify(map));
  } catch {
    // Ignore quota/private-mode storage failures.
  }
}

/** Computes half-life decayed frecency bonus for a command id. */
export function computeFrecencyBonus(
  id: string,
  frecency: FrecencyMap,
  now: number = Date.now(),
): number {
  const entry = frecency[id];
  if (!entry || entry.count <= 0) return 0;
  const elapsedMs = Math.max(0, now - entry.lastUsedAt);
  const decayed = entry.count * Math.pow(0.5, elapsedMs / HALF_LIFE_MS);
  if (decayed < 0.01) return 0;
  // Smooth log-compressed boost capped at MAX_FRECENCY_BONUS.
  return Math.min(MAX_FRECENCY_BONUS, Math.log1p(decayed) * 14);
}

/** Records a command execution with half-life decay on its prior count. */
export function recordCommandUsage(id: string, now: number = Date.now()): FrecencyMap {
  const map = readFrecency();
  const existing = map[id];
  const decayedCount = existing
    ? existing.count * Math.pow(0.5, Math.max(0, now - existing.lastUsedAt) / HALF_LIFE_MS)
    : 0;
  map[id] = {
    count: decayedCount + 1,
    lastUsedAt: now,
  };

  // Prune lowest-weight entries if the map grows past the storage bound.
  const keys = Object.keys(map);
  if (keys.length > MAX_STORED_ENTRIES) {
    keys.sort((a, b) => computeFrecencyBonus(b, map, now) - computeFrecencyBonus(a, map, now));
    for (const staleKey of keys.slice(MAX_STORED_ENTRIES)) {
      delete map[staleKey];
    }
  }

  writeFrecency(map);
  return map;
}

export function clearFrecency(): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.removeItem(FRECENCY_STORAGE_KEY);
  } catch {
    // Ignore
  }
}

export interface RankableItem {
  id: string;
  label: string;
  keywords?: readonly string[];
  description?: string;
}

export interface RankedItem<T extends RankableItem> {
  item: T;
  score: number;
  indices: number[];
}

/**
 * Filters and ranks candidate items for `query`, blending boundary-weighted
 * fuzzy score with localStorage half-life frecency decay.
 */
export function rankPaletteItems<T extends RankableItem>(
  items: readonly T[],
  query: string,
  frecency: FrecencyMap,
  now: number = Date.now(),
): Array<RankedItem<T>> {
  const trimmed = query.trim();
  const ranked: Array<RankedItem<T>> = [];

  for (const item of items) {
    const match = fuzzyScoreEntry(trimmed, item.label, item.keywords, item.description);
    if (!match) continue;
    const bonus = computeFrecencyBonus(item.id, frecency, now);
    ranked.push({
      item,
      score: match.score + bonus,
      indices: match.indices,
    });
  }

  ranked.sort((a, b) => b.score - a.score);
  return ranked;
}

export type PaletteMode = 'all' | 'commands' | 'spaces' | 'references' | 'ask';

export interface ParsedPaletteQuery {
  mode: PaletteMode;
  query: string;
}

/** Parses leading prefix modes: `>` commands, `@` spaces/files, `#` references, `?` ask AI. */
export function parsePaletteQuery(raw: string): ParsedPaletteQuery {
  const trimmedStart = raw.trimStart();
  if (trimmedStart.startsWith('>')) {
    return { mode: 'commands', query: trimmedStart.slice(1).trimStart() };
  }
  if (trimmedStart.startsWith('@')) {
    return { mode: 'spaces', query: trimmedStart.slice(1).trimStart() };
  }
  if (trimmedStart.startsWith('#')) {
    return { mode: 'references', query: trimmedStart.slice(1).trimStart() };
  }
  if (trimmedStart.startsWith('?')) {
    return { mode: 'ask', query: trimmedStart.slice(1).trim() };
  }
  return { mode: 'all', query: raw };
}
