import { defaultFilter } from 'cmdk';

import { normalizeFrecencyBoost, type FrecencyMap } from './frecency';

export type PaletteMode = 'all' | 'commands' | 'routes' | 'ask';

export interface ParsedPaletteQuery {
  mode: PaletteMode;
  /** Query text with any leading mode prefix (`>`, `/`, `?`) stripped. */
  query: string;
}

/** Parse leading Raycast-style prefix operators (`>`, `/`, `?`) from palette input. */
export function parsePaletteQuery(raw: string): ParsedPaletteQuery {
  const trimmedStart = raw.trimStart();
  if (trimmedStart.startsWith('?')) {
    return { mode: 'ask', query: trimmedStart.slice(1).trim() };
  }
  if (trimmedStart.startsWith('>')) {
    return { mode: 'commands', query: trimmedStart.slice(1).trim() };
  }
  if (trimmedStart.startsWith('/')) {
    return { mode: 'routes', query: trimmedStart.slice(1).trim() };
  }
  return { mode: 'all', query: raw };
}

/**
 * While the library is being searched, a command stays listed only if the query
 * matches whole runs of it. Letters scattered through a name score below this.
 */
const MIN_COMMAND_MATCH = 0.5;

/** Just under the weakest command kept beside them (`MIN_COMMAND_MATCH` scaled). */
const BEST_DOCUMENT_SCORE = 0.43;

/** Rows whose value is only a unique id: they match on the words in `keywords`. */
const ID_VALUE_PREFIXES = ['space-', 'recent-doc-', 'recent-search-'];

/** Two characters, not all spaces, before the library is searched. */
export function isSearchableQuery(query: string): boolean {
  return query.length >= 2 && query.trim().length > 0;
}

export interface PaletteFilterContext {
  /** Whether a nested action sub-page is active (no prefix stripping on sub-page search). */
  inSubPage: boolean;
  /** Map of `search-result-<id>` -> server rank index (0 = best). */
  searchResultRank: ReadonlyMap<string, number>;
  /** Map of normalized item value -> command id for frecency boosting. */
  valueToCommandId: ReadonlyMap<string, string>;
  frecency: FrecencyMap;
}

/**
 * Custom `cmdk` filter that:
 * 1. Keeps backend document search results mounted in exact relevance order.
 * 2. Strips leading `>`, `/`, `?` mode prefixes before fuzzy-matching commands/routes.
 * 3. Keeps all commands/routes visible when only a mode prefix (`>` or `/`) is typed.
 * 4. Lists a command the query really names above the documents, and drops
 *    chance matches while the library is being searched.
 * 5. Applies a gentle frecency tie-break boost to frequently used commands.
 */
export function createPaletteFilter(context: PaletteFilterContext) {
  return (value: string, search: string, keywords?: string[]): number => {
    const normalizedValue = value.trim();

    if (context.inSubPage) {
      const subQuery = search.trim();
      if (!subQuery) return 1;
      return defaultFilter(normalizedValue, subQuery, keywords);
    }

    if (normalizedValue === 'ask-in-chat') {
      return 1;
    }

    if (normalizedValue.startsWith('search-result-')) {
      const rank = context.searchResultRank.get(normalizedValue) ?? 0;
      // Preserve backend hybrid rank order inside cmdk's descending score sort.
      return Math.max(0.1, BEST_DOCUMENT_SCORE - rank * 0.0005);
    }

    const { mode, query } = parsePaletteQuery(search);
    const effectiveSearch = query.trim();

    const commandId =
      context.valueToCommandId.get(normalizedValue) ??
      context.valueToCommandId.get(normalizedValue.toLowerCase());
    const boost = commandId ? normalizeFrecencyBoost(context.frecency[commandId]) : 0;

    if (!effectiveSearch) {
      return 0.8 + boost * 0.19;
    }

    const baseScore = ID_VALUE_PREFIXES.some((prefix) => normalizedValue.startsWith(prefix))
      ? defaultFilter((keywords ?? []).join(' '), effectiveSearch)
      : defaultFilter(normalizedValue, effectiveSearch, keywords);
    const minimum = mode === 'all' && isSearchableQuery(query) ? MIN_COMMAND_MATCH : 0;
    if (baseScore <= 0 || baseScore < minimum) return 0;

    return Math.min(0.99, baseScore * 0.88 + boost * 0.11);
  };
}
