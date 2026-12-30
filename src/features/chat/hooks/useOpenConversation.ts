import { useCallback } from 'react';

import { type ApiClient, useApi } from '@/contexts/ApiContext';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { useAppNavigate, type AppNavigate } from '@/hooks/app/useAppNavigate';
import { boundScopeOf, conversationHref } from '@/shared/conversations/conversationHref';
import { toast } from '@/stores/toastStore';
import type { Conversation } from '@/types/domain/conversation';

import type { NavigateOptions } from 'react-router';

type Shown = Pick<Conversation, 'id' | 'explorerRoot' | 'programId' | 'reviewId' | 'tangentParentId'>;

/**
 * Goes to the screen a conversation lives on and has it shown there: Chat, or
 * the Explorer folder, review or course it is bound to. Those screens keep
 * their own choice of thread, so they are told which one was asked for.
 *
 * `parent` is a tangent's parent. The tangent is shown beside it, wherever that
 * is: a tangent about code in a review is itself bound to the folder only.
 */
export function showConversation(
  conversation: Shown,
  parent: Shown | null,
  navigate: AppNavigate,
  options?: NavigateOptions,
): void {
  const owner = parent ?? conversation;
  const scope = boundScopeOf(owner);
  if (scope !== null) {
    conversationUiStore.setState({
      requestedThread: { id: owner.id, scope },
      ...(parent ? { requestedTangent: { parentId: parent.id, tangentId: conversation.id, handedOff: true } } : {}),
    });
  }
  // Chat finds a tangent's parent itself, and opens the tangent beside it.
  navigate(conversationHref(scope === null ? conversation : owner), options);
}

/** Reads a conversation, or says why it can't be opened. */
async function readConversation(api: ApiClient, id: string): Promise<Conversation | null> {
  const result = await api.getConversation(id);
  if (!result.ok) {
    toast.error("Couldn't open that chat", { message: result.error });
    return null;
  }
  const conversation = result.data.conversation as Conversation | null;
  if (!conversation) toast.error('That chat no longer exists');
  return conversation;
}

/** The parent of a tangent, `null` for any other chat, `undefined` when it couldn't be read, which is then said. */
export async function readTangentParent(
  api: ApiClient,
  conversation: Shown,
): Promise<Conversation | null | undefined> {
  if (!conversation.tangentParentId) return null;
  return (await readConversation(api, conversation.tangentParentId)) ?? undefined;
}

/** Opens a conversation by id, wherever it lives. */
export function useOpenConversation(): (id: string) => Promise<void> {
  const api = useApi();
  const navigate = useAppNavigate();
  return useCallback(
    async (id: string) => {
      const conversation = await readConversation(api, id);
      if (!conversation) return;
      const parent = await readTangentParent(api, conversation);
      if (parent !== undefined) showConversation(conversation, parent, navigate);
    },
    [api, navigate],
  );
}
