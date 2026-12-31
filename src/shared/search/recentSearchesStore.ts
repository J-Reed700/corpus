import { create } from 'zustand';

export interface RecentPaletteItem {
  id: string;
  label: string;
  timestamp: number;
}

const MAX_RECENT_ITEMS = 5;
const STORAGE_KEY = 'lattice-command-palette';

interface StoredRecentState {
  recentSearches: RecentPaletteItem[];
  recentDocuments: RecentPaletteItem[];
}

function parseRecentItem(value: unknown): RecentPaletteItem | null {
  if (!value || typeof value !== 'object') return null;
  const record = value as Record<string, unknown>;
  if (typeof record.id !== 'string' || typeof record.label !== 'string') return null;
  const timestamp =
    typeof record.timestamp === 'number' && Number.isFinite(record.timestamp)
      ? record.timestamp
      : 0;
  return { id: record.id, label: record.label, timestamp };
}

function loadStoredRecents(): StoredRecentState {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { recentSearches: [], recentDocuments: [] };
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') {
      return { recentSearches: [], recentDocuments: [] };
    }
    const record = parsed as { recentSearches?: unknown; recentDocuments?: unknown };
    return {
      recentSearches: Array.isArray(record.recentSearches)
        ? record.recentSearches
            .map(parseRecentItem)
            .filter((item): item is RecentPaletteItem => item !== null)
            .slice(0, MAX_RECENT_ITEMS)
        : [],
      recentDocuments: Array.isArray(record.recentDocuments)
        ? record.recentDocuments
            .map(parseRecentItem)
            .filter((item): item is RecentPaletteItem => item !== null)
            .slice(0, MAX_RECENT_ITEMS)
        : [],
    };
  } catch (error) {
    console.error('Failed to load command palette state:', error);
    return { recentSearches: [], recentDocuments: [] };
  }
}

function persistRecents(state: StoredRecentState): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Preference persistence is best-effort.
  }
}

interface RecentSearchesStore extends StoredRecentState {
  addRecentSearch: (search: string) => void;
  addRecentDocument: (id: string, label: string) => void;
  clearRecentSearches: () => void;
  hydrateFromStorage: () => void;
}

/**
 * Shared client store for recent searches and recently opened documents.
 *
 * Replaces the implicit `localStorage['lattice-command-palette']` side-channel
 * between `features/palette` and `features/search`.
 */
export const useRecentSearchesStore = create<RecentSearchesStore>((set) => ({
  ...loadStoredRecents(),

  addRecentSearch: (search: string) =>
    set((state) => {
      const now = Date.now();
      const nextItem: RecentPaletteItem = {
        id: `search-${now}`,
        label: search,
        timestamp: now,
      };
      const recentSearches = [
        nextItem,
        ...state.recentSearches.filter((item) => item.label !== search),
      ].slice(0, MAX_RECENT_ITEMS);
      persistRecents({ recentSearches, recentDocuments: state.recentDocuments });
      return { recentSearches };
    }),

  addRecentDocument: (id: string, label: string) =>
    set((state) => {
      const nextItem: RecentPaletteItem = {
        id,
        label,
        timestamp: Date.now(),
      };
      const recentDocuments = [
        nextItem,
        ...state.recentDocuments.filter((item) => item.id !== id),
      ].slice(0, MAX_RECENT_ITEMS);
      persistRecents({ recentSearches: state.recentSearches, recentDocuments });
      return { recentDocuments };
    }),

  clearRecentSearches: () =>
    set((state) => {
      persistRecents({ recentSearches: [], recentDocuments: state.recentDocuments });
      return { recentSearches: [] };
    }),

  hydrateFromStorage: () => set(loadStoredRecents()),
}));
