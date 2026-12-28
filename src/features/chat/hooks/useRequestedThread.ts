import { useEffect } from 'react';

import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { toast } from '@/stores/toastStore';

/**
 * Shows the thread another screen asked for (`showConversation`) on a surface
 * that hosts its own: Explorer, Review and a course's Tutor. The request waits
 * while the surface is still opening its folder, review or course.
 */
export function useRequestedThread({
  scope,
  threads,
  loaded,
  refreshing,
  select,
  onOpenChat,
}: {
  /** The folder, review or course on screen. */
  scope: string | null;
  threads: ReadonlyArray<{ id: string }>;
  /** The thread list of `scope` has arrived. */
  loaded: boolean;
  /** The list is being refreshed, so a thread missing from it may yet appear. */
  refreshing: boolean;
  select: (id: string) => void;
  onOpenChat?: () => void;
}): void {
  const requested = conversationUiStore((state) => state.requestedThread);

  useEffect(() => {
    if (!requested || !loaded || requested.scope !== scope) return;
    const listed = threads.some((thread) => thread.id === requested.id);
    if (!listed && refreshing) return;
    conversationUiStore.setState({ requestedThread: null });
    onOpenChat?.();
    if (listed) {
      select(requested.id);
      return;
    }
    // A tangent asked for with it would otherwise wait for a parent that never comes.
    conversationUiStore.setState((state) =>
      state.requestedTangent?.parentId === requested.id ? { requestedTangent: null } : state);
    toast.error("That chat isn't in this list", { message: 'It may have been archived or deleted.' });
  }, [loaded, onOpenChat, refreshing, requested, scope, select, threads]);
}
