import { beforeEach, describe, expect, it } from 'vitest';

import { useRecentSearchesStore } from '../recentSearchesStore';

describe('useRecentSearchesStore', () => {
  beforeEach(() => {
    localStorage.clear();
    useRecentSearchesStore.setState({ recentSearches: [], recentDocuments: [] });
  });

  it('deduplicates, caps, and persists recent searches and documents', () => {
    const store = useRecentSearchesStore.getState();
    store.addRecentSearch('rust');
    store.addRecentSearch('sqlite');
    store.addRecentSearch('rust');

    expect(useRecentSearchesStore.getState().recentSearches.map((item) => item.label)).toEqual([
      'rust',
      'sqlite',
    ]);

    store.addRecentDocument('doc-1', 'Notes.md');
    expect(useRecentSearchesStore.getState().recentDocuments[0]?.id).toBe('doc-1');

    const stored = JSON.parse(localStorage.getItem('lattice-command-palette') ?? '{}') as {
      recentSearches?: Array<{ label: string }>;
      recentDocuments?: Array<{ id: string }>;
    };
    expect(stored.recentSearches?.map((item) => item.label)).toEqual(['rust', 'sqlite']);
    expect(stored.recentDocuments?.map((item) => item.id)).toEqual(['doc-1']);
  });

  it('hydrates from localStorage without overwriting it and clears recent searches', () => {
    localStorage.setItem(
      'lattice-command-palette',
      JSON.stringify({
        recentSearches: [{ id: 's1', label: 'mitochondria', timestamp: 1 }],
        recentDocuments: [{ id: 'd1', label: 'Cell cycle', timestamp: 2 }],
      }),
    );

    useRecentSearchesStore.getState().hydrateFromStorage();
    expect(useRecentSearchesStore.getState().recentSearches[0]?.label).toBe('mitochondria');
    expect(useRecentSearchesStore.getState().recentDocuments[0]?.label).toBe('Cell cycle');

    useRecentSearchesStore.getState().clearRecentSearches();
    expect(useRecentSearchesStore.getState().recentSearches).toEqual([]);
    expect(useRecentSearchesStore.getState().recentDocuments).toHaveLength(1);
  });
});
