import type { ReactNode } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { formatQuotedDraft, useChatDeepLinks, type NewConversationOutcome } from '@/features/chat/hooks/useChatDeepLinks';
import { GENERAL_SPACE_ID } from '@/features/spaces/model/spaces';
import { conversationDraftKey, readDraft, useDraftStore } from '@/shared/drafts/drafts';
import { deferred } from '@/tests/helpers/deferred';

const h = vi.hoisted(() => ({
  store: {} as Record<string, unknown>,
  linkDocumentToSpace: vi.fn(),
  fetchDocumentFileName: vi.fn(),
  uiSetState: vi.fn(),
  toast: { success: vi.fn(), error: vi.fn() },
  scrollToMessage: vi.fn(),
  handleNewConversation: vi.fn<() => Promise<NewConversationOutcome>>(),
}));

vi.mock('@/shared/conversations/conversationsStore', () => ({
  useConversationsStore: <T,>(selector?: (_s: Record<string, unknown>) => T) =>
    (selector ? selector(h.store) : h.store),
}));
vi.mock('@/features/chat/hooks/useDocumentLinkRequest', () => ({
  useLinkDocumentToSpaceMutation: () => ({ mutateAsync: h.linkDocumentToSpace }),
  fetchDocumentFileName: h.fetchDocumentFileName,
}));
vi.mock('@/features/chat/stores/conversationUiStore', () => ({
  conversationUiStore: { setState: h.uiSetState },
}));
vi.mock('@/stores/toastStore', () => ({ toast: h.toast }));
vi.mock('@/utils/chat/chatMessageNavigation', () => ({ scrollToMessage: h.scrollToMessage }));

type Entry = string | { pathname: string; search?: string; state?: unknown };

function Harness() {
  useChatDeepLinks({ handleNewConversation: h.handleNewConversation });
  const location = useLocation();
  return (
    <output
      data-testid="location"
      data-address={location.pathname + location.search}
      data-has-state={String(location.state !== null)}
    >
      {location.search}
    </output>
  );
}

let queryClient: QueryClient;

const renderHookHost = (entry: Entry) => {
  function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>
        <MemoryRouter initialEntries={[entry]}>{children}</MemoryRouter>
      </QueryClientProvider>
    );
  }
  return render(<Harness />, { wrapper: Wrapper });
};

const search = () => screen.getByTestId('location').textContent;
const address = () => screen.getByTestId('location').dataset.address;
const hasState = () => screen.getByTestId('location').dataset.hasState;

const makeStore = (overrides: Record<string, unknown> = {}) => ({
  loadConversations: vi.fn().mockResolvedValue(undefined),
  setSelectedSpace: vi.fn(),
  selectConversation: vi.fn().mockResolvedValue(undefined),
  activeConversationId: null,
  conversations: [],
  loadConversationLinkedDocuments: vi.fn().mockResolvedValue(undefined),
  ...overrides,
});

describe('useChatDeepLinks', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    queryClient = new QueryClient();
    h.store = makeStore();
    h.handleNewConversation.mockResolvedValue({ ok: true, conversationId: 'new-1' });
    h.linkDocumentToSpace.mockResolvedValue({ ok: true, data: null });
    h.fetchDocumentFileName.mockResolvedValue('notes.md');
    h.scrollToMessage.mockReturnValue(undefined);
    useDraftStore.setState({ drafts: {} });
  });

  afterEach(() => {
    useDraftStore.setState({ drafts: {} });
  });

  it('formats single and multi-line quotes with trailing blank line', () => {
    expect(formatQuotedDraft('Alpha')).toBe('> Alpha\n\n');
    expect(formatQuotedDraft('Line 1\nLine 2')).toBe('> Line 1\n> Line 2\n\n');
  });

  it('consumes spaceId, new, documentId, and router state atomically while keeping unrelated params', async () => {
    const creating = deferred<NewConversationOutcome>();
    h.handleNewConversation.mockReturnValueOnce(creating.promise);
    h.store = makeStore({ activeConversationId: 'old' });

    const view = renderHookHost({
      pathname: '/chat',
      search: '?spaceId=history&new=1&documentId=d1&view=all',
      state: { quote: 'Primary source' },
    });

    await waitFor(() => expect(search()).toBe('?view=all'));
    expect(hasState()).toBe('false');
    expect(h.store.setSelectedSpace).toHaveBeenCalledWith('history');
    expect(h.store.loadConversations).toHaveBeenCalledWith({ spaceId: 'history' });
    expect(h.handleNewConversation).toHaveBeenCalledTimes(1);
    expect(readDraft(conversationDraftKey('old'))).toBe('');
    expect(h.linkDocumentToSpace).not.toHaveBeenCalled();

    await act(async () => {
      creating.resolve({ ok: true, conversationId: 'fresh' });
      await creating.promise;
    });

    expect(readDraft(conversationDraftKey('fresh'))).toBe('> Primary source\n\n');

    h.store = { ...h.store, activeConversationId: 'fresh', conversations: [{ id: 'fresh', spaceId: 'history' }] };
    view.rerender(<Harness />);
    await waitFor(() =>
      expect(h.linkDocumentToSpace).toHaveBeenCalledWith({ documentId: 'd1', spaceId: 'history' }),
    );
  });

  it('maps ?spaceId=all to null selected space', async () => {
    renderHookHost('/chat?spaceId=all');
    await waitFor(() => expect(search()).toBe(''));
    expect(h.store.setSelectedSpace).toHaveBeenCalledWith(null);
    expect(h.store.loadConversations).toHaveBeenCalledWith({ spaceId: null });
  });

  it('writes plain location.state.draft directly into the target conversation draft without quoting', async () => {
    h.store = makeStore({ activeConversationId: 'c1' });
    renderHookHost({
      pathname: '/chat',
      search: '?conversationId=c2',
      state: { draft: '  Explain the treaty  ' },
    });

    expect(readDraft(conversationDraftKey('c1'))).toBe('');
    expect(readDraft(conversationDraftKey('c2'))).toBe('Explain the treaty');
    expect(h.store.selectConversation).toHaveBeenCalledWith('c2');
    await waitFor(() => expect(hasState()).toBe('false'));
  });

  it('falls back to waiting for the next active conversation when create returns no id', async () => {
    const creating = deferred<NewConversationOutcome>();
    h.handleNewConversation.mockReturnValueOnce(creating.promise);
    h.store = makeStore({ activeConversationId: 'old' });

    function Wrapper({ children }: { children: ReactNode }) {
      return (
        <QueryClientProvider client={queryClient}>
          <MemoryRouter initialEntries={[{ pathname: '/chat', search: '?new=1', state: { quote: 'Fallback' } }]}>
            {children}
          </MemoryRouter>
        </QueryClientProvider>
      );
    }

    const view = render(<Harness />, { wrapper: Wrapper });

    await act(async () => {
      creating.resolve({ ok: true });
      await creating.promise;
    });

    // Still on 'old' -> skipped.
    expect(readDraft(conversationDraftKey('old'))).toBe('');

    h.store = { ...h.store, activeConversationId: 'fresh-id' };
    view.rerender(<Harness />);
    expect(readDraft(conversationDraftKey('fresh-id'))).toBe('> Fallback\n\n');
  });

  it('does not overwrite navigation back to /chat when a bound conversationId arrives alongside spaceId', async () => {
    h.store = makeStore({
      activeConversationId: 'c1',
      conversations: [{ id: 'x1', explorerRoot: '/repo' }, { id: 'c1' }],
    });

    renderHookHost('/chat?spaceId=history&conversationId=x1');

    await waitFor(() => expect(address()).toBe('/explorer?root=%2Frepo'));
    expect(h.uiSetState).toHaveBeenCalledWith({ requestedThread: { id: 'x1', scope: '/repo' } });
  });

  it('links ?documentId= into General space when the conversation has no custom space', async () => {
    h.store = makeStore({ activeConversationId: 'c1', conversations: [{ id: 'c1', spaceId: null }] });
    renderHookHost('/chat?documentId=d42');

    await waitFor(() =>
      expect(h.linkDocumentToSpace).toHaveBeenCalledWith({ documentId: 'd42', spaceId: GENERAL_SPACE_ID }),
    );
    expect(h.store.loadConversationLinkedDocuments).toHaveBeenCalledWith('c1');
    expect(h.toast.success).toHaveBeenCalledWith('Asking about notes.md.');
  });
});
