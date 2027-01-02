import { afterEach, describe, expect, it } from 'vitest';

import {
  clearFrecency,
  computeFrecencyBonus,
  fuzzyScoreEntry,
  fuzzyScoreText,
  parsePaletteQuery,
  rankPaletteItems,
  recordCommandUsage,
} from '../fuzzyRank';

afterEach(() => {
  clearFrecency();
});

describe('fuzzyScoreText', () => {
  it('ranks exact equality > exact prefix > word/camelCase boundary > acronym > subsequence', () => {
    const exact = fuzzyScoreText('chat', 'Chat');
    const prefix = fuzzyScoreText('chat', 'Chat settings');
    const boundary = fuzzyScoreText('chat', 'New chat thread');
    const camel = fuzzyScoreText('cc', 'clearCache');
    const acronym = fuzzyScoreText('ks', 'Keyboard shortcuts');
    const subseq = fuzzyScoreText('ks', 'Bookmarks');

    expect(exact).not.toBeNull();
    expect(prefix).not.toBeNull();
    expect(boundary).not.toBeNull();
    expect(camel).not.toBeNull();
    expect(acronym).not.toBeNull();
    expect(subseq).not.toBeNull();

    expect(exact!.score).toBeGreaterThan(prefix!.score);
    expect(prefix!.score).toBeGreaterThan(boundary!.score);
    expect(acronym!.score).toBeGreaterThan(subseq!.score);
    expect(camel!.indices).toEqual([0, 5]);
    expect(acronym!.indices).toEqual([0, 9]);
  });

  it('prefers path-segment boundaries over mid-word matches', () => {
    const segment = fuzzyScoreText('cp', 'src/command-palette.css');
    const mid = fuzzyScoreText('cp', 'accepting');
    expect(segment).not.toBeNull();
    expect(mid).not.toBeNull();
    expect(segment!.score).toBeGreaterThan(mid!.score);
  });

  it('returns null when query is not a subsequence', () => {
    expect(fuzzyScoreText('xyz', 'Settings')).toBeNull();
  });

  it('discounts keyword-only matches below direct label matches', () => {
    const direct = fuzzyScoreEntry('settings', 'Settings', ['preferences']);
    const viaKeyword = fuzzyScoreEntry('settings', 'Preferences', ['settings']);
    expect(direct).not.toBeNull();
    expect(viaKeyword).not.toBeNull();
    expect(direct!.score).toBeGreaterThan(viaKeyword!.score);
  });
});

describe('frecency half-life decay', () => {
  it('decays weight by half every 7 days and boosts frequently executed commands', () => {
    const t0 = 1_700_000_000_000;
    const sevenDays = 7 * 24 * 60 * 60 * 1000;
    const map = recordCommandUsage('go.settings', t0);
    const fresh = computeFrecencyBonus('go.settings', map, t0);
    const weekLater = computeFrecencyBonus('go.settings', map, t0 + sevenDays);
    expect(fresh).toBeGreaterThan(weekLater);
    expect(weekLater).toBeGreaterThan(0);

    const items = [
      { id: 'go.search', label: 'Search' },
      { id: 'go.settings', label: 'Settings' },
    ];
    recordCommandUsage('go.settings', t0);
    recordCommandUsage('go.settings', t0 + 1000);
    const updated = recordCommandUsage('go.settings', t0 + 2000);
    const ranked = rankPaletteItems(items, 'se', updated, t0 + 3000);
    expect(ranked[0].item.id).toBe('go.settings');
  });
});

describe('parsePaletteQuery', () => {
  it('recognizes >, @, #, ? prefixes and defaults to all', () => {
    expect(parsePaletteQuery('> clear')).toEqual({ mode: 'commands', query: 'clear' });
    expect(parsePaletteQuery('@ research')).toEqual({ mode: 'spaces', query: 'research' });
    expect(parsePaletteQuery('# citation')).toEqual({ mode: 'references', query: 'citation' });
    expect(parsePaletteQuery('? how does fusion work')).toEqual({ mode: 'ask', query: 'how does fusion work' });
    expect(parsePaletteQuery('canopy')).toEqual({ mode: 'all', query: 'canopy' });
  });
});
