import { describe, expect, it } from 'vitest';

import { fileFixture } from '../../__tests__/fixtures';
import { buildFileRailTree } from '../fileTree';

describe('buildFileRailTree', () => {
  const files = [
    fileFixture('src/features/git-review/FileRail.tsx'),
    fileFixture('src/features/git-review/MapGrid.tsx'),
    fileFixture('docs/guide.md'),
    fileFixture('README.md'),
  ];

  it('compacts single-child directory chains and lists directories before root files', () => {
    const rows = buildFileRailTree(files, new Set());
    expect(rows.map((row) => (row.kind === 'dir' ? `D:${row.label}(${row.fileCount})` : `F:${row.file.path}@${row.depth}`))).toEqual([
      'D:docs(1)',
      'F:docs/guide.md@1',
      'D:src/features/git-review(2)',
      'F:src/features/git-review/FileRail.tsx@1',
      'F:src/features/git-review/MapGrid.tsx@1',
      'F:README.md@0',
    ]);
  });

  it('hides descendant files under collapsed directories', () => {
    const rows = buildFileRailTree(files, new Set(['src/features/git-review']));
    expect(rows.some((row) => row.kind === 'file' && row.file.path.startsWith('src/'))).toBe(false);
    expect(rows.find((row) => row.kind === 'dir' && row.dirPath === 'src/features/git-review')).toMatchObject({
      collapsed: true,
      fileCount: 2,
    });
  });
});
