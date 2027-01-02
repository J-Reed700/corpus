import { useCallback, type RefObject } from 'react';

import { domAnimation, LazyMotion, m } from 'framer-motion';

import { ChatEmptyStateIngestDelta } from '@/features/chat/components/ChatEmptyStateIngestDelta';
import { ChatStarters } from '@/features/chat/components/ChatStarters';
import { CompactionStatus } from '@/features/chat/components/CompactionStatus';
import { ConversationLinkedDocumentsPanel } from '@/features/chat/components/ConversationLinkedDocumentsPanel';
import { ConversationNavigator } from '@/features/chat/components/ConversationNavigator';
import { Message, type MessageConversationMeta } from '@/features/chat/components/Message';
import { StarterList } from '@/features/chat/components/StarterList';
import {
  VirtualizedMessageList,
  type VirtualizedMessageListHandle,
} from '@/features/chat/components/VirtualizedMessageList';
import type { CompactionRun } from '@/features/chat/stores/compactionStore';
import type {
  CompactionRecord,
  ConversationMessage,
  OptimisticMessage,
  ToolPreferences,
} from '@/types/domain/conversation';

type ThreadMessage = ConversationMessage | OptimisticMessage;

interface ChatThreadRegionProps {
  activeConversationId: string;
  messages: ThreadMessage[];
  scrollContainerRef: RefObject<HTMLDivElement | null>;
  messageListRef: RefObject<VirtualizedMessageListHandle | null>;
  shouldAutoScrollRef: RefObject<boolean>;
  visibleMessage: { conversationId: string | null; index: number };
  freshMessageKeys: Set<string>;
  getMessageKey: (message: ThreadMessage) => string;
  getPersistedMessageId: (message: ThreadMessage) => string | null;
  onVisibleIndexChange: (index: number) => void;
  onNavigateToMessage: (index: number) => void;
  onNavigateToLatest: () => void;
  prefersReducedMotion: boolean | null;
  threadStartsAfter: string | undefined;
  chatModelSeesImages: boolean;
  conversationMeta?: MessageConversationMeta;
  starters?: string[];
  effectiveStartersNote?: string;
  startersSpaceId: string | null;
  onPickStarter: (question: string) => void;
  compactionRecord: CompactionRecord | null;
  compactionRun?: CompactionRun;
  onCancelCompaction: (conversationId: string) => void;
  onDismissCompaction: (conversationId: string) => void;
  scopedSpaceName: string | null;
  onMoveToGeneral: () => void;
  resolveEffectiveToolPreferences?: () => ToolPreferences;
}

export function ChatThreadRegion({
  activeConversationId,
  messages,
  scrollContainerRef,
  messageListRef,
  shouldAutoScrollRef,
  visibleMessage,
  freshMessageKeys,
  getMessageKey,
  getPersistedMessageId,
  onVisibleIndexChange,
  onNavigateToMessage,
  onNavigateToLatest,
  prefersReducedMotion,
  threadStartsAfter,
  chatModelSeesImages,
  conversationMeta,
  starters,
  effectiveStartersNote,
  startersSpaceId,
  onPickStarter,
  compactionRecord,
  compactionRun,
  onCancelCompaction,
  onDismissCompaction,
  scopedSpaceName,
  onMoveToGeneral,
  resolveEffectiveToolPreferences,
}: ChatThreadRegionProps) {
  const renderMessageItem = useCallback(
    (message: ThreadMessage, index: number) => {
      const key = getMessageKey(message);
      const previous = index > 0 ? messages[index - 1] : null;
      const next = index < messages.length - 1 ? messages[index + 1] : null;
      const showCompactionDivider =
        Boolean(compactionRecord) &&
        'id' in message &&
        message.id === compactionRecord?.upToMessageId;
      return (
        <>
          <Message
            message={message}
            isFresh={!prefersReducedMotion && freshMessageKeys.has(key)}
            isLastTurn={index === messages.length - 1}
            previousMessageId={
              previous ? ('id' in previous ? previous.id : undefined) : threadStartsAfter
            }
            nextMessageId={next && 'id' in next ? next.id : undefined}
            chatModelSeesImages={chatModelSeesImages}
            conversationMeta={conversationMeta}
            resolveEffectiveToolPreferences={resolveEffectiveToolPreferences}
          />
          {showCompactionDivider && compactionRecord && (
            <div
              className="chat-column mx-auto flex w-full items-center gap-3 px-3.5 py-2 @md:px-6"
              role="separator"
              aria-label="Context compacted"
            >
              <div className="h-px flex-1 bg-[hsl(var(--border-default))]" />
              <span className="text-xxs uppercase tracking-wide text-[hsl(var(--text-muted))]">
                Context compacted
              </span>
              <div className="h-px flex-1 bg-[hsl(var(--border-default))]" />
            </div>
          )}
        </>
      );
    },
    [
      chatModelSeesImages,
      compactionRecord,
      conversationMeta,
      freshMessageKeys,
      getMessageKey,
      messages,
      prefersReducedMotion,
      resolveEffectiveToolPreferences,
      threadStartsAfter,
    ],
  );

  return (
    <div className="relative flex min-h-0 flex-1">
      <div
        ref={scrollContainerRef}
        className={`min-h-0 min-w-0 flex-1 overflow-y-auto ${messages.length >= 2 ? '@md:px-8' : ''}`}
        onScroll={(event) => {
          const container = event.currentTarget;
          const distanceFromBottom =
            container.scrollHeight - container.scrollTop - container.clientHeight;
          shouldAutoScrollRef.current = distanceFromBottom <= 96;
        }}
      >
        <div className="chat-column chat-thread-column mx-auto w-full">
          {messages.length === 0 ? (
            <div className="flex min-h-[50vh] flex-col items-center justify-center px-3.5 @md:px-6">
              <div className="w-full max-w-[520px]">
                {starters || effectiveStartersNote ? (
                  <StarterList starters={starters ?? []} note={effectiveStartersNote} onPick={onPickStarter} />
                ) : (
                  <>
                    <ChatStarters spaceId={startersSpaceId} onPick={onPickStarter} />
                    <ChatEmptyStateIngestDelta />
                  </>
                )}
              </div>
            </div>
          ) : (
            <LazyMotion features={domAnimation}>
              <m.div
                key={activeConversationId}
                initial={prefersReducedMotion ? false : { opacity: 0 }}
                animate={{ opacity: 1 }}
                transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
              >
                <VirtualizedMessageList
                  ref={messageListRef}
                  items={messages}
                  scrollElementRef={scrollContainerRef}
                  getKey={getMessageKey}
                  getMessageId={getPersistedMessageId}
                  onVisibleIndexChange={onVisibleIndexChange}
                  renderItem={renderMessageItem}
                />
              </m.div>
            </LazyMotion>
          )}

          {/* Where a /compact stands: running, then what it did or why not. */}
          {compactionRun && (
            <CompactionStatus
              key={`${activeConversationId}-${compactionRun.startedAt}`}
              run={compactionRun}
              onCancel={() => onCancelCompaction(activeConversationId)}
              onDismiss={() => onDismissCompaction(activeConversationId)}
            />
          )}

          {/* Sticky sources-in-this-conversation footer, above the composer */}
          <div className="chat-column mx-auto w-full px-3.5 @md:px-6">
            <ConversationLinkedDocumentsPanel
              conversationId={activeConversationId}
              scopedSpaceName={scopedSpaceName}
              onMoveToGeneral={onMoveToGeneral}
            />
          </div>
        </div>
      </div>

      <ConversationNavigator
        key={activeConversationId}
        messages={messages}
        activeIndex={visibleMessage.conversationId === activeConversationId ? visibleMessage.index : messages.length - 1}
        getKey={getMessageKey}
        onNavigate={onNavigateToMessage}
        onLatest={onNavigateToLatest}
      />
    </div>
  );
}
