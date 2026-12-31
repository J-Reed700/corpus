import { describe, expect, it } from 'vitest';

import { basename } from '../path';

describe('basename', () => {
  it('extracts the final segment for POSIX and Windows paths', () => {
    expect(basename('/Users/alex/notes/guide.md')).toBe('guide.md');
    expect(basename('C:\\Users\\alex\\notes\\guide.md')).toBe('guide.md');
    expect(basename('/Users/alex/folder/')).toBe('folder');
    expect(basename('standalone.txt')).toBe('standalone.txt');
    expect(basename('/')).toBe('/');
  });
});
