import { useRef } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { shallow } from 'zustand/shallow';

import { ConversationsProvider } from '@/features/chat/controller/ConversationsProvider';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import type { ConversationMessage, OptimisticMessage } from '@/types/domain/conversation';

const reconcileSpy = vi.hoisted(() => vi.fn());
vi.mock('@/features/chat/controller/optimisticMessages', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/features/chat/controller/optimisticMessages')>();
  return {
    ...actual,
    reconcilePersistedMessages: (...args: Parameters<typeof actual.reconcilePersistedMessages>) => {
      reconcileSpy(...args);
      return actual.reconcilePersistedMessages(...args);
    },
  };
});

vi.mock('@/features/chat/controller/useConversationsController', () => ({
  useConversationsController: () => ({
    spaces: [],
    selectedSpaceId: null,
    filterMode: 'all',
    searchQuery: '',
    conversations: [{ id: 'c1', title: 'Test', updatedAt: '2026-01-01T00:00:00Z', messages: [] }],
    conversationsById: new Map([['c1', { id: 'c1', title: 'Test', updatedAt: '2026-01-01T00:00:00Z', messages: [] }]]),
    messageBookmarks: [],
    messageBookmarkMap: new Map(),
    activeConversationId: 'c1',
    isLoading: false,
    conversationsUnavailable: false,
    isLoadingBookmarks: false,
    inFlightGenerations: new Map([['c1', 'req-1']]),
    error: null,
    optimisticMessages: new Map(),
    lastMessageSources: new Map(),
    messageVerification: new Map(),
    messageRetrieval: new Map(),
    messageTurn: new Map(),
    liveRetrieval: new Map(),
    liveSteps: new Map(),
    liveModel: new Map(),
    composerDraft: null,
    linkedDocumentsByConversationId: new Map(),
    webSourcesByConversationId: new Map(),
    documentSpaceMembershipsByDocumentId: new Map(),
  }),
}));

function HistoricalRowProbe({ messageId }: { messageId: string }) {
  const renders = useRef(0);
  renders.current += 1;
  const slice = useConversationsStore((s) => ({
    bookmark: s.messageBookmarkMap.get(messageId),
    verification: s.messageVerification.get(messageId),
    turn: s.messageTurn.get(messageId),
  }), shallow);
  return (
    <div data-testid="historical-renders" data-has-turn={String(Boolean(slice.turn))}>
      {renders.current}
    </div>
  );
}

function StreamingRowProbe({ tempId }: { tempId: string }) {
  const content = useConversationsStore((s) => s.optimisticMessages.get(tempId)?.content ?? '');
  return <div data-testid="streaming-content">{content}</div>;
}

describe('ConversationsProvider streaming hot path', () => {
  beforeEach(() => {
    conversationUiStore.setState({
      activeConversationId: 'c1',
      optimisticMessages: new Map(),
      liveRetrieval: new Map(),
      liveSteps: new Map(),
      liveModel: new Map(),
      inFlightGenerations: new Map([['c1', 'req-1']]),
    });
  });

  it('skips reconcilePersistedMessages on mid-stream assistant token deltas and keeps historical rows from re-rendering', () => {
    const queryClient = new QueryClient();
    const persisted: ConversationMessage[] = [
      {
        id: 'u1',
        conversationId: 'c1',
        role: 'user',
        content: 'Hello',
        tokens: 2,
        status: 'completed',
        createdAt: '2026-01-01T00:00:00Z',
        metadata: JSON.stringify({ requestId: 'req-1' }),
      },
    ];
    queryClient.setQueryData(conversationKeys.messages('c1'), persisted);

    const assistantInitial: OptimisticMessage = {
      tempId: 'a-temp',
      conversationId: 'c1',
      role: 'assistant',
      content: '',
      status: 'pending',
      createdAt: '2026-01-01T00:00:01Z',
    };
    conversationUiStore.setState({
      optimisticMessages: new Map([['a-temp', assistantInitial]]),
    });

    reconcileSpy.mockClear();

    render(
      <QueryClientProvider client={queryClient}>
        <ConversationsProvider>
          <HistoricalRowProbe messageId="u1" />
          <StreamingRowProbe tempId="a-temp" />
        </ConversationsProvider>
      </QueryClientProvider>,
    );

    const callsAfterMount = reconcileSpy.mock.calls.length;
    const initialHistoricalRenders = Number(screen.getByTestId('historical-renders').textContent);

    // Push 5 mid-stream token deltas to the pending assistant message.
    for (const chunk of ['One ', 'two ', 'three ', 'four ', 'five.']) {
      act(() => {
        conversationUiStore.setState((current) => {
          const next = new Map(current.optimisticMessages);
          const existing = next.get('a-temp')!;
          next.set('a-temp', { ...existing, content: existing.content + chunk });
          return { optimisticMessages: next };
        });
      });
    }

    expect(screen.getByTestId('streaming-content')).toHaveTextContent('One two three four five.');
    // Zero extra reconcilePersistedMessages calls during mid-stream token deltas!
    expect(reconcileSpy.mock.calls.length).toBe(callsAfterMount);
    // Zero re-renders of historical rows on token commits!
    expect(Number(screen.getByTestId('historical-renders').textContent)).toBe(initialHistoricalRenders);
  });
});
