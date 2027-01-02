import { useCallback, useEffect, useState, type RefObject } from 'react';

import { ArrowDown } from 'lucide-react';

import { ChatEmptyStateIngestDelta } from '@/features/chat/components/ChatEmptyStateIngestDelta';
import { ChatStarters } from '@/features/chat/components/ChatStarters';
import { CompactionStatus } from '@/features/chat/components/CompactionStatus';
import { ConversationLinkedDocumentsPanel } from '@/features/chat/components/ConversationLinkedDocumentsPanel';
import { ConversationNavigator } from '@/features/chat/components/ConversationNavigator';
import { Message } from '@/features/chat/components/Message';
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
  const [isAtBottom, setIsAtBottom] = useState(true);

  useEffect(() => {
    setIsAtBottom(true);
  }, [activeConversationId]);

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
          const atBottom = distanceFromBottom <= 96;
          shouldAutoScrollRef.current = atBottom;
          setIsAtBottom((prev) => (prev === atBottom ? prev : atBottom));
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
            <div
              key={activeConversationId}
              className={prefersReducedMotion ? undefined : 'animate-in fade-in-0 duration-150'}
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
            </div>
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

      {!isAtBottom && messages.length > 0 && (
        <div className="pointer-events-none absolute inset-x-0 bottom-3 z-20 flex justify-center">
          <button
            type="button"
            onClick={() => {
              setIsAtBottom(true);
              onNavigateToLatest();
            }}
            aria-label="Jump to latest"
            className="pressable pointer-events-auto inline-flex h-8 items-center gap-1.5 rounded-full border border-border-default bg-surface-overlay px-3 text-xs font-medium text-text-primary shadow-md transition-[background-color,border-color,scale] duration-fast hover:border-border-strong hover:bg-surface-raised focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
          >
            <ArrowDown className="h-3.5 w-3.5 text-accent" strokeWidth={2} aria-hidden="true" />
            <span>Latest</span>
          </button>
        </div>
      )}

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
