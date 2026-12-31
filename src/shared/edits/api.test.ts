import { describe, expect, it } from 'vitest';

import { contentEditKeys } from './api';

describe('contentEditKeys', () => {
  it('shares the content-edits root prefix across all key factories', () => {
    const ref = { kind: 'workspaceNote' as const, key: 'note-1' };
    expect(contentEditKeys.all).toEqual(['content-edits']);
    expect(contentEditKeys.open(ref).slice(0, 1)).toEqual(contentEditKeys.all);
    expect(contentEditKeys.history(ref).slice(0, 1)).toEqual(contentEditKeys.all);
    expect(contentEditKeys.list({ scope: null, contents: [ref], since: null }).slice(0, 1)).toEqual(contentEditKeys.all);
  });
});
