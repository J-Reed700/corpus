import { createElement, useCallback, type ReactNode } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { reconcilePersistedMessages } from '@/features/chat/controller/optimisticMessages';
import { useConversationsController } from '@/features/chat/controller/useConversationsController';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { ConversationSnapshotProvider } from '@/shared/conversations/conversationsStore';
import type { ConversationsState } from '@/shared/conversations/conversationsStore.types';
import type { ConversationMessage, OptimisticMessage } from '@/types/domain/conversation';

import type { StoreApi } from 'zustand/vanilla';

function readLiveOverlay(queryClient: ReturnType<typeof useQueryClient>): Partial<ConversationsState> {
  const ui = conversationUiStore.getState();
  const persisted = ui.activeConversationId
    ? queryClient.getQueryData<ConversationMessage[]>(conversationKeys.messages(ui.activeConversationId))
    : undefined;
  const optimisticMessages = ui.activeConversationId && persisted
    ? reconcilePersistedMessages(ui.optimisticMessages, ui.activeConversationId, persisted)
    : ui.optimisticMessages;
  return {
    optimisticMessages,
    liveRetrieval: ui.liveRetrieval,
    liveSteps: ui.liveSteps,
    liveModel: ui.liveModel,
  };
}

/**
 * Returns the changed pending assistant entries when an optimistic map update
 * consists strictly of mid-stream token deltas (no user messages added/removed
 * or status transitions), or `null` when full reconciliation is required.
 */
function streamingAssistantDeltas(
  prev: Map<string, OptimisticMessage>,
  next: Map<string, OptimisticMessage>,
): Array<[string, OptimisticMessage]> | null {
  if (prev.size !== next.size) return null;
  let deltas: Array<[string, OptimisticMessage]> | null = null;
  for (const [tempId, nextMessage] of next) {
    const prevMessage = prev.get(tempId);
    if (!prevMessage) return null;
    if (prevMessage === nextMessage) continue;
    if (
      prevMessage.role !== 'assistant'
      || nextMessage.role !== 'assistant'
      || prevMessage.status !== 'pending'
      || nextMessage.status !== 'pending'
    ) {
      return null;
    }
    deltas ??= [];
    deltas.push([tempId, nextMessage]);
  }
  return deltas;
}

export function ConversationsProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const controller = useConversationsController();
  const getLiveOverlay = useCallback(() => readLiveOverlay(queryClient), [queryClient]);
  const subscribeLive = useCallback((store: StoreApi<ConversationsState>) => (
    conversationUiStore.subscribe((next, prev) => {
      const optimisticChanged = next.optimisticMessages !== prev.optimisticMessages;
      const metadataChanged =
        next.liveRetrieval !== prev.liveRetrieval
        || next.liveSteps !== prev.liveSteps
        || next.liveModel !== prev.liveModel;

      if (!optimisticChanged && !metadataChanged) {
        return;
      }

      // Mid-stream token deltas only mutate pending assistant content/reply;
      // patch those entries directly without re-running `reconcilePersistedMessages`
      // on every animation frame.
      if (optimisticChanged && !metadataChanged && next.activeConversationId === prev.activeConversationId) {
        const deltas = streamingAssistantDeltas(prev.optimisticMessages, next.optimisticMessages);
        if (deltas !== null) {
          const patched = new Map(store.getState().optimisticMessages);
          for (const [tempId, message] of deltas) {
            patched.set(tempId, message);
          }
          store.setState({ optimisticMessages: patched });
          return;
        }
      }

      store.setState(readLiveOverlay(queryClient));
    })
  ), [queryClient]);
  return createElement(
    ConversationSnapshotProvider,
    { value: controller, getLiveOverlay, subscribeLive },
    children,
  );
}
