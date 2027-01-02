import { describe, expect, it } from 'vitest';

import { filterFuzzyPaths, scoreFuzzyPath } from '../fuzzyPath';
import { commonIncludePrefix, matchesGlob, matchesGlobFilters } from '../globMatch';

describe('fuzzyPath (Quick Open)', () => {
  it('weights basename and path-segment boundaries higher than scattered middle matches', () => {
    const paths = [
      'src/features/alpha/components/FileViewer.tsx',
      'src/features/git-review/components/FileRail.tsx',
      'src/utils/profile_trailer.ts',
    ];
    const ranked = filterFuzzyPaths(paths, 'fr');
    expect(ranked[0]?.path).toBe('src/features/git-review/components/FileRail.tsx');
  });

  it('scores exact basename matches first and records match indices', () => {
    const exact = scoreFuzzyPath('src/lib/code/CodeSurface.tsx', 'CodeSurface.tsx');
    const partial = scoreFuzzyPath('src/lib/code/CodeSurfaceHelper.tsx', 'CodeSurface.tsx');
    expect(exact).not.toBeNull();
    expect(exact!.indices.length).toBe('CodeSurface.tsx'.length);
    if (partial) expect(exact!.score).toBeGreaterThan(partial.score);
  });

  it('returns all matches without imposing an arbitrary file cap', () => {
    const many = Array.from({ length: 1_500 }, (_, i) => `src/mod_${i}/file_${i}.ts`);
    const all = filterFuzzyPaths(many, 'file');
    expect(all).toHaveLength(1_500);
  });
});

describe('globMatch (ExplorerSearch path filters)', () => {
  it('matches filename globs, directory prefixes, and recursive double-star globs', () => {
    expect(matchesGlob('src/features/explorer/ExplorerTree.tsx', '*.tsx')).toBe(true);
    expect(matchesGlob('src/features/explorer/ExplorerTree.tsx', 'src/features/**')).toBe(true);
    expect(matchesGlob('src/features/explorer/ExplorerTree.tsx', 'src/features/')).toBe(true);
    expect(matchesGlob('src/features/explorer/ExplorerTree.test.tsx', '*.test.tsx')).toBe(true);
    expect(matchesGlob('src/features/explorer/ExplorerTree.tsx', '*.test.tsx')).toBe(false);
  });

  it('combines include and exclude filters cleanly', () => {
    expect(
      matchesGlobFilters('src/features/explorer/ExplorerTree.tsx', ['src/**'], ['*.test.tsx']),
    ).toBe(true);
    expect(
      matchesGlobFilters('src/features/explorer/ExplorerTree.test.tsx', ['src/**'], ['*.test.tsx']),
    ).toBe(false);
    expect(commonIncludePrefix(['src/features/**/*.ts'])).toBe('src/features');
    expect(commonIncludePrefix(['*.ts'])).toBeNull();
  });
});
