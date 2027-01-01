export type ConversationCleanupReason = 'closed' | 'deleted';

export interface ConversationLifecycleRegistry {
  register: (
    conversationId: string,
    cleanup: (reason?: ConversationCleanupReason) => void,
  ) => () => void;
  cleanupConversation: (conversationId: string, reason?: ConversationCleanupReason) => void;
  cleanupAll: () => void;
}

export function createConversationLifecycleRegistry(): ConversationLifecycleRegistry {
  const cleanupsByConversation = new Map<string, Set<(reason?: ConversationCleanupReason) => void>>();

  const register = (
    conversationId: string,
    cleanup: (reason?: ConversationCleanupReason) => void,
  ): (() => void) => {
    const cleanups =
      cleanupsByConversation.get(conversationId) ??
      new Set<(reason?: ConversationCleanupReason) => void>();
    cleanups.add(cleanup);
    cleanupsByConversation.set(conversationId, cleanups);

    return () => {
      const current = cleanupsByConversation.get(conversationId);
      current?.delete(cleanup);
      if (current?.size === 0) cleanupsByConversation.delete(conversationId);
    };
  };

  const cleanupConversation = (
    conversationId: string,
    reason: ConversationCleanupReason = 'closed',
  ): void => {
    const cleanups = cleanupsByConversation.get(conversationId);
    cleanupsByConversation.delete(conversationId);
    cleanups?.forEach(cleanup => cleanup(reason));
  };

  const cleanupAll = (): void => {
    [...cleanupsByConversation.keys()].forEach(conversationId => cleanupConversation(conversationId));
  };

  return { register, cleanupConversation, cleanupAll };
}
