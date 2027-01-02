import { surfaceHref } from '@/shared/navigation/surfaces';
import type { Conversation } from '@/types/domain/conversation';

type Bindings = Pick<Conversation, 'explorerRoot' | 'programId' | 'reviewId'>;

/**
 * What a bound chat lives beside: its review, its folder or its course, in the
 * order the app decides it (a review's chat is bound to the folder too). `null`
 * for a chat of the Chat page.
 */
export const boundScopeOf = (conversation: Bindings): string | null =>
  conversation.reviewId || conversation.explorerRoot || conversation.programId || null;

/**
 * The address that opens a conversation at one of its messages. Chat reads the
 * conversation, and sends one that is bound elsewhere on to where it lives.
 */
export const conversationMessageHref = (conversationId: string, messageId: string): string =>
  `/chat?${new URLSearchParams({ conversationId, messageId }).toString()}`;

/** The address of the screen a conversation is shown on. */
export function conversationHref(conversation: Bindings & Pick<Conversation, 'id'>): string {
  if (conversation.reviewId) return `/review?${new URLSearchParams({ review: conversation.reviewId }).toString()}`;
  if (conversation.explorerRoot) return surfaceHref('explorer', { root: conversation.explorerRoot });
  if (conversation.programId) {
    return `/studio?${new URLSearchParams({ course: conversation.programId, tab: 'tutor' }).toString()}`;
  }
  return `/chat?${new URLSearchParams({ conversationId: conversation.id }).toString()}`;
}
