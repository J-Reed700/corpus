/**
 * MRU / frecency tracking for Command Palette actions.
 *
 * Persists usage counts and timestamps in localStorage with exponential time
 * decay so frequently and recently used commands rise naturally within their
 * group and fuzzy search results.
 */

export const FRECENCY_STORAGE_KEY = 'sourcework-palette-frecency';

/** 72-hour half-life: recent uses stay strong while older bursts decay smoothly. */
const HALF_LIFE_MS = 72 * 60 * 60 * 1000;
const LN2 = Math.LN2;

export interface FrecencyEntry {
  count: number;
  lastUsedAt: number;
}

export type FrecencyMap = Record<string, FrecencyEntry>;

function isValidEntry(value: unknown): value is FrecencyEntry {
  if (!value || typeof value !== 'object') return false;
  const record = value as Record<string, unknown>;
  return (
    typeof record.count === 'number' &&
    Number.isFinite(record.count) &&
    record.count > 0 &&
    typeof record.lastUsedAt === 'number' &&
    Number.isFinite(record.lastUsedAt) &&
    record.lastUsedAt >= 0
  );
}

export function loadFrecency(): FrecencyMap {
  try {
    const raw = localStorage.getItem(FRECENCY_STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    const result: FrecencyMap = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (isValidEntry(value)) {
        result[key] = { count: value.count, lastUsedAt: value.lastUsedAt };
      }
    }
    return result;
  } catch {
    return {};
  }
}

export function persistFrecency(map: FrecencyMap): void {
  try {
    localStorage.setItem(FRECENCY_STORAGE_KEY, JSON.stringify(map));
  } catch {
    // Preference persistence is best-effort when storage is unavailable or full.
  }
}

export function recordCommandUsage(
  id: string,
  current?: FrecencyMap,
  now: number = Date.now(),
): FrecencyMap {
  const base = current ?? loadFrecency();
  const prev = base[id];
  const next: FrecencyMap = {
    ...base,
    [id]: {
      count: (prev?.count ?? 0) + 1,
      lastUsedAt: now,
    },
  };
  persistFrecency(next);
  return next;
}

export function computeFrecencyScore(
  entry: FrecencyEntry | undefined,
  now: number = Date.now(),
): number {
  if (!entry || entry.count <= 0) return 0;
  const ageMs = Math.max(0, now - entry.lastUsedAt);
  const decay = Math.exp((-LN2 * ageMs) / HALF_LIFE_MS);
  return entry.count * decay;
}

/**
 * Normalize raw frecency score into [0, 1) via saturating curve so it can be
 * blended safely into fuzzy-filter match scores without swamping exact hits.
 */
export function normalizeFrecencyBoost(
  entry: FrecencyEntry | undefined,
  now: number = Date.now(),
): number {
  const score = computeFrecencyScore(entry, now);
  if (score <= 0) return 0;
  return score / (score + 4);
}

/**
 * Stable sort placing higher-frecency items first while preserving default
 * registration order for unused items and exact ties.
 */
export function sortByFrecency<T extends { id: string }>(
  items: readonly T[],
  frecency: FrecencyMap,
  now: number = Date.now(),
): T[] {
  let anyUsed = false;
  for (const item of items) {
    if (frecency[item.id]) {
      anyUsed = true;
      break;
    }
  }
  if (!anyUsed) return [...items];

  return [...items]
    .map((item, index) => ({
      item,
      index,
      score: computeFrecencyScore(frecency[item.id], now),
    }))
    .sort((a, b) => (b.score !== a.score ? b.score - a.score : a.index - b.index))
    .map((entry) => entry.item);
}
