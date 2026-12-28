import type { ReactNode } from 'react';

import { act, renderHook } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ApiProvider } from '@/contexts/ApiContext';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { createTestApi } from '@/tests/apiClient';

import { useOpenConversation } from './useOpenConversation';
import { useRequestedThread } from './useRequestedThread';

const toast = vi.hoisted(() => ({ error: vi.fn() }));
vi.mock('@/stores/toastStore', () => ({ toast }));

beforeEach(() => {
  toast.error.mockClear();
  conversationUiStore.setState({ requestedThread: null, requestedTangent: null });
});

async function open(answer: unknown) {
  const api = createTestApi({ getConversation: vi.fn().mockResolvedValue(answer) });
  let address = '';
  const Probe = () => {
    const here = useLocation();
    address = here.pathname + here.search;
    return null;
  };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiProvider client={api}>
      <MemoryRouter initialEntries={['/memory']}>{children}<Probe /></MemoryRouter>
    </ApiProvider>
  );
  const { result } = renderHook(() => useOpenConversation(), { wrapper });
  await act(() => result.current('c1'));
  return address;
}

const found = (conversation: Record<string, unknown> | null) => ({
  ok: true, data: { conversation: conversation && { id: 'c1', ...conversation } },
});

describe('useOpenConversation', () => {
  it('opens a Chat conversation in Chat, asking no other screen for it', async () => {
    expect(await open(found({}))).toBe('/chat?conversationId=c1');
    expect(conversationUiStore.getState().requestedThread).toBeNull();
  });

  it('opens an Explorer thread in its folder', async () => {
    expect(await open(found({ explorerRoot: '/work/app' }))).toBe('/explorer?root=%2Fwork%2Fapp');
    expect(conversationUiStore.getState().requestedThread).toEqual({ id: 'c1', scope: '/work/app' });
  });

  it('opens a tangent of an Explorer thread beside its parent', async () => {
    await open(found({ explorerRoot: '/work/app', tangentParentId: 'p1' }));
    expect(conversationUiStore.getState()).toMatchObject({
      requestedThread: { id: 'p1', scope: '/work/app' },
      requestedTangent: { parentId: 'p1', tangentId: 'c1', handedOff: true },
    });
  });

  it.each([
    ['is gone', found(null)],
    ['cannot be read', { ok: false, error: 'database is locked' }],
  ])('stays where it is and says so when the chat %s', async (_why, answer) => {
    expect(await open(answer)).toBe('/memory');
    expect(toast.error).toHaveBeenCalledTimes(1);
  });
});

describe('useRequestedThread', () => {
  const host = (initial: Partial<Parameters<typeof useRequestedThread>[0]>) => {
    const select = vi.fn();
    const onOpenChat = vi.fn();
    const base = { scope: '/work/app', threads: [{ id: 't1' }, { id: 't2' }], loaded: true, refreshing: false, select, onOpenChat };
    const view = renderHook((props: Partial<typeof base>) => useRequestedThread({ ...base, ...props }), {
      initialProps: initial as Partial<typeof base>,
    });
    return { ...view, select, onOpenChat };
  };
  const ask = (id: string) => act(() => conversationUiStore.setState({ requestedThread: { id, scope: '/work/app' } }));

  it('waits for its folder and its threads, then shows the one asked for, once', () => {
    const { rerender, select, onOpenChat } = host({ scope: '/work/previous' });
    ask('t2');
    rerender({ loaded: false });
    expect(select).not.toHaveBeenCalled();

    rerender({});
    expect(select).toHaveBeenCalledExactlyOnceWith('t2');
    expect(onOpenChat).toHaveBeenCalledTimes(1);
    expect(conversationUiStore.getState().requestedThread).toBeNull();
  });

  it('waits for a refresh before calling a thread missing', () => {
    const { rerender, select } = host({ refreshing: true });
    ask('t3');
    expect(toast.error).not.toHaveBeenCalled();
    rerender({ refreshing: false, threads: [{ id: 't3' }] });
    expect(select).toHaveBeenCalledExactlyOnceWith('t3');
  });

  it('says so when the thread is not there', () => {
    const { select } = host({});
    ask('gone');
    expect(select).not.toHaveBeenCalled();
    expect(toast.error).toHaveBeenCalledTimes(1);
    expect(conversationUiStore.getState().requestedThread).toBeNull();
  });
});
