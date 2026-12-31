import { describe, expect, it } from 'vitest';

import { basename } from '../path';

describe('basename', () => {
  it('extracts the final filename segment for POSIX and Windows paths', () => {
    expect(basename('/Users/alex/notes/guide.md')).toBe('guide.md');
    expect(basename('C:\\Users\\alex\\notes\\guide.md')).toBe('guide.md');
    expect(basename('C:\\notes\\')).toBe('C:\\notes\\');
    expect(basename('standalone.txt')).toBe('standalone.txt');
    expect(basename('/')).toBe('/');
  });
});
