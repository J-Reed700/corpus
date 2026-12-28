import { describe, expect, it } from 'vitest';

import { boundScopeOf, conversationHref } from './conversationHref';

const chat = (bindings: { explorerRoot?: string; reviewId?: string; programId?: string }) => ({
  id: 'c 1', explorerRoot: null, reviewId: null, programId: null, ...bindings,
});

describe('where a conversation is shown', () => {
  it.each([
    [chat({}), '/chat?conversationId=c+1', null],
    [chat({ explorerRoot: '/work/my app' }), '/explorer?root=%2Fwork%2Fmy+app', '/work/my app'],
    [chat({ explorerRoot: '/work/app', reviewId: 'r1' }), '/review?review=r1', 'r1'],
    [chat({ programId: 'rust' }), '/studio?course=rust&tab=tutor', 'rust'],
  ])('%o', (conversation, href, scope) => {
    expect(conversationHref(conversation)).toBe(href);
    expect(boundScopeOf(conversation)).toBe(scope);
  });
});
