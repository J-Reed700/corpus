import { useCallback } from 'react';


import { useApi } from '@/contexts/ApiContext';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { useAppNavigate, type AppNavigate } from '@/hooks/useAppNavigate';
import { boundScopeOf, conversationHref } from '@/shared/conversations/conversationHref';
import { toast } from '@/stores/toastStore';
import type { Conversation } from '@/types/conversation';

import type { NavigateOptions } from 'react-router';

/**
 * Goes to the screen a conversation lives on and has it shown there: Chat, or
 * the Explorer folder, review or course it is bound to. Those screens keep
 * their own choice of thread, so they are told which one was asked for.
 */
export function showConversation(
  conversation: Pick<Conversation, 'id' | 'explorerRoot' | 'programId' | 'reviewId' | 'tangentParentId'>,
  navigate: AppNavigate,
  options?: NavigateOptions,
): void {
  const scope = boundScopeOf(conversation);
  if (scope !== null) {
    const { id, tangentParentId } = conversation;
    conversationUiStore.setState({
      requestedThread: { id: tangentParentId ?? id, scope },
      ...(tangentParentId ? { requestedTangent: { parentId: tangentParentId, tangentId: id, handedOff: true } } : {}),
    });
  }
  navigate(conversationHref(conversation), options);
}

/** Opens a conversation by id, wherever it lives. */
export function useOpenConversation(): (id: string) => Promise<void> {
  const api = useApi();
  const navigate = useAppNavigate();
  return useCallback(
    async (id: string) => {
      const result = await api.getConversation(id);
      if (!result.ok) {
        toast.error("Couldn't open that chat", { message: result.error });
        return;
      }
      const conversation = result.data.conversation as Conversation | null;
      if (!conversation) {
        toast.error('That chat no longer exists');
        return;
      }
      showConversation(conversation, navigate);
    },
    [api, navigate],
  );
}
