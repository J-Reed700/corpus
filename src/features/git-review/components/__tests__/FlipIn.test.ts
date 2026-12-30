import { describe, expect, it } from 'vitest';

import { repoRelativePath } from '../FlipIn';

describe('repoRelativePath', () => {
  it('leaves paths unchanged when Explorer is at the repository root', () => {
    expect(repoRelativePath('/repo/sourcework', '/repo/sourcework', 'src/main.rs')).toBe('src/main.rs');
    expect(repoRelativePath('/repo/sourcework/', '/repo/sourcework', '/src/main.rs')).toBe('src/main.rs');
  });

  it('prepends the subdirectory when Explorer is opened inside a subfolder of the repository', () => {
    expect(repoRelativePath('/repo/sourcework', '/repo/sourcework/crates/core', 'src/lib.rs')).toBe(
      'crates/core/src/lib.rs',
    );
  });

  it('handles Windows separators and drive-letter casing', () => {
    expect(repoRelativePath('C:\\Repo\\Sourcework', 'c:\\repo\\sourcework\\packages\\ui', 'index.ts')).toBe(
      'packages/ui/index.ts',
    );
  });
});
