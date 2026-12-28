/**
 * Lightweight shell/boot surface for `@/features/chat`.
 *
 * Kept separate from `@/features/chat` (`ChatView`/`ChatPanel`) so `AppProviders`,
 * `RootLayout`, and `RailSpacesSection` never pull full chat UI, Tiptap, or
 * `framer-motion` into the cold-boot entry chunk.
 */
export { ConversationsProvider } from './controller/ConversationsProvider';
export { useDeepResearchJobs } from './hooks/useDeepResearchJobs';
export { useOpenConversation } from './hooks/useOpenConversation';
export { listenForTurnEnds } from './hooks/useTurnEnds';
export { conversationUiStore, useConversationUiStore } from './stores/conversationUiStore';
