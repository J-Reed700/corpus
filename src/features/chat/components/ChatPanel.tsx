import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { ChatErrorBanner } from '@/features/chat/components/ChatErrorBanner';
import { chatPaletteCommands } from '@/features/chat/components/chatPaletteCommands';
import { ChatThreadRegion } from '@/features/chat/components/ChatThreadRegion';
import { Composer } from '@/features/chat/components/composer/Composer';
import { ConversationMemoryPanel } from '@/features/chat/components/ConversationMemoryPanel';
import { ImportFailuresNotice } from '@/features/chat/components/ImportFailuresNotice';
import type { MessageConversationMeta } from '@/features/chat/components/Message';
import { NoConversationOpen } from '@/features/chat/components/NoConversationOpen';
import { ConversationTangents } from '@/features/chat/components/tangents/ConversationTangents';
import type { ChatPanelProps } from '@/features/chat/components/tangents/types';
import { UtilityModelNotice } from '@/features/chat/components/UtilityModelNotice';
import { useAttachmentImport } from '@/features/chat/hooks/useAttachmentImport';
import { useChatCompaction } from '@/features/chat/hooks/useChatCompaction';
import { useChatModelState } from '@/features/chat/hooks/useChatModelState';
import { useChatSwitchActions } from '@/features/chat/hooks/useChatSwitchActions';
import { useComposer } from '@/features/chat/hooks/useComposer';
import { useOpenConversation } from '@/features/chat/hooks/useOpenConversation';
import { usePrefersReducedMotion } from '@/features/chat/hooks/usePrefersReducedMotion';
import { useThreadMessages } from '@/features/chat/hooks/useThreadMessages';
import { useThreadScroll } from '@/features/chat/hooks/useThreadScroll';
import { GENERAL_SPACE_ID, useOpenSpaces } from '@/features/spaces';
import type { PaletteCommand } from '@/shared/commands/paletteCommandsStore';
import { useRegisterPaletteCommands } from '@/shared/commands/useRegisterPaletteCommands';
import { isBoundChat } from '@/shared/conversations/boundChats';
import { useConversationsStore, useThreadStartsAfter } from '@/shared/conversations/conversationsStore';
import type { ConversationsState } from '@/shared/conversations/conversationsStore.types';
import { toast } from '@/stores/toastStore';
import type { OptimisticMessage } from '@/types/domain/conversation';
import { isUnavailableChatModel } from '@/utils/chat/chatModelSelection';
import { createDefaultConversationTitle } from '@/utils/chat/conversationTitles';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

export type { ChatPanelProps } from '@/features/chat/components/tangents/types';

const NO_COMMANDS: PaletteCommand[] = [];
const EMPTY_OPTIMISTIC: readonly OptimisticMessage[] = [];

export function ChatPanel({
  composerNotice,
  composerChips,
  starters,
  startersNote,
  embedded = false,
  autoFocus = false,
  showErrorBanner,
  showHeaderTitle = false,
}: ChatPanelProps = {}) {
  const activeConversationId = useConversationsStore((state) => state.activeConversationId);
  const conversations = useConversationsStore((state) => state.conversations);
  const conversationsById = useConversationsStore((state) => state.conversationsById);
  const spaces = useConversationsStore((state) => state.spaces);
  const selectedSpaceId = useConversationsStore((state) => state.selectedSpaceId);
  const isSending = useConversationsStore((state) =>
    Boolean(state.activeConversationId && state.inFlightGenerations.has(state.activeConversationId)),
  );
  const scopedOptimisticRef = useRef<readonly OptimisticMessage[]>(EMPTY_OPTIMISTIC);
  const selectScopedOptimistic = useCallback(
    (state: ConversationsState): readonly OptimisticMessage[] => {
      const targetId = state.activeConversationId;
      const prev = scopedOptimisticRef.current;
      if (!targetId || !state.optimisticMessages) {
        if (prev.length === 0) return prev;
        scopedOptimisticRef.current = EMPTY_OPTIMISTIC;
        return EMPTY_OPTIMISTIC;
      }
      const next: OptimisticMessage[] = [];
      for (const message of state.optimisticMessages.values()) {
        if (message.conversationId === targetId || message.conversationId === 'temp') {
          next.push(message);
        }
      }
      if (next.length === 0) {
        if (prev.length === 0) return prev;
        scopedOptimisticRef.current = EMPTY_OPTIMISTIC;
        return EMPTY_OPTIMISTIC;
      }
      if (next.length === prev.length && next.every((item, index) => item === prev[index])) {
        return prev;
      }
      scopedOptimisticRef.current = next;
      return next;
    },
    [],
  );
  const optimisticMessages = useConversationsStore(selectScopedOptimistic);
  const pinnedModel = useConversationsStore((state) =>
    state.activeConversationId && state.inFlightGenerations.has(state.activeConversationId)
      ? state.liveModel?.get(state.activeConversationId)
      : undefined,
  );
  const messageRetrieval = useConversationsStore((state) => state.messageRetrieval);
  const messageTurn = useConversationsStore((state) => state.messageTurn);
  const cancelGeneration = useConversationsStore((state) => state.cancelGeneration);
  const error = useConversationsStore((state) => state.error);
  const clearError = useConversationsStore((state) => state.clearError);
  const createConversation = useConversationsStore((state) => state.createConversation);
  const regenerateResponse = useConversationsStore((state) => state.regenerateResponse);
  const forkConversation = useConversationsStore((state) => state.forkConversation);
  const openConversation = useOpenConversation();
  const threadStartsAfter = useThreadStartsAfter();

  const [isCreatingConversation, setIsCreatingConversation] = useState(false);
  // The memory reader is an overlay off the palette, like the source reader:
  // a read-only look at what was recorded, never a place to edit it.
  const [isMemoryOpen, setIsMemoryOpen] = useState(false);
  const panelRef = useRef<HTMLDivElement>(null);
  const modelLabelRef = useRef<HTMLButtonElement>(null);
  const prefersReducedMotion = usePrefersReducedMotion();

  const { messages, messageContentById, getMessageKey, getPersistedMessageId } = useThreadMessages(
    activeConversationId,
    conversations,
    optimisticMessages,
  );
  const {
    scrollContainerRef,
    messageListRef,
    shouldAutoScrollRef,
    visibleMessage,
    handleVisibleMessage,
    navigateToMessage,
    navigateToLatest,
    freshMessageKeys,
  } = useThreadScroll({ activeConversationId, messages, getMessageKey, prefersReducedMotion });

  const {
    compactionRun,
    dismissCompaction,
    handleCancelCompaction,
    isCompacting,
    compactionRecord,
    handleCompact,
  } = useChatCompaction({
    activeConversationId,
    conversations,
    scrollContainerRef,
    shouldAutoScrollRef,
  });

  const handleCancel = async () => {
    if (!activeConversationId || !isSending) return;
    await cancelGeneration(activeConversationId);
  };

  const activeConversation = useMemo(
    () => (activeConversationId
      ? (conversationsById?.get(activeConversationId)
        ?? conversations.find((conversation) => conversation.id === activeConversationId)
        ?? null)
      : null),
    [conversations, conversationsById, activeConversationId],
  );
  const activeConversationTitle = activeConversation?.title ?? null;
  const activeConversationSpaceId = activeConversation?.spaceId ?? null;
  const activeExplorerRoot = activeConversation?.explorerRoot ?? null;
  const activeReviewId = activeConversation?.reviewId ?? null;
  const activeModelChoice = activeConversation?.modelChoice;
  const conversationMeta = useMemo<MessageConversationMeta>(
    () => ({
      activeConversationId,
      title: activeConversationTitle,
      spaceId: activeConversationSpaceId,
      explorerRoot: activeExplorerRoot,
      reviewId: activeReviewId,
      modelChoice: activeModelChoice,
      isBusy: isSending,
    }),
    [
      activeConversationId,
      activeConversationTitle,
      activeConversationSpaceId,
      activeExplorerRoot,
      activeReviewId,
      activeModelChoice,
      isSending,
    ],
  );
  const conversationSpaceId = activeConversationSpaceId;
  const isScopedToLinkedFiles = Boolean(
    conversationSpaceId && conversationSpaceId !== GENERAL_SPACE_ID,
  );
  /**
   * Which space the empty state's suggested questions come from. The chat being
   * shown decides; before one exists, the sidebar's selection is the next best
   * answer, because that is the space the first message will land in.
   */
  const startersSpaceId = conversationSpaceId ?? selectedSpaceId ?? null;

  const attachments = useAttachmentImport({
    dropTargetRef: panelRef,
    conversationId: activeConversationId ?? null,
  });

  const openSpaces = useOpenSpaces();
  const conversationSpaceName =
    spaces.find((space) => space.id === conversationSpaceId)?.name ?? null;
  // With General alone there is nothing to choose and nothing to explain.
  const showSpacePicker = Boolean(
    activeConversationId && conversationSpaceName && (openSpaces.length > 1 || isScopedToLinkedFiles),
  );

  const {
    downloadedModels,
    modelChoice,
    effectiveModel,
    defaultModelOption,
    chatModelOptions,
    degradedReason,
    activeModelLabel,
    hasChatModel,
    chatModelSeesImages,
    chatWarmupPhase,
    isChatUnavailable,
  } = useChatModelState({
    conversationModelChoice: activeConversation?.modelChoice,
    pinnedModel,
  });

  // Report the completed turn. Initial retrieval can fail and a later tool
  // search can recover while generation is still running.
  const retrievalUnavailableReason = useMemo(() => {
    if (!activeConversationId || isSending) return null;
    const conversationMessages =
      conversations.find((conversation) => conversation.id === activeConversationId)?.messages ?? [];
    for (let index = conversationMessages.length - 1; index >= 0; index -= 1) {
      const candidate = conversationMessages[index];
      if (candidate.role !== 'assistant') continue;
      const trace = messageRetrieval.get(candidate.id);
      if (trace && (trace.files > 0 || trace.passages > 0)) return null;
      return trace?.unavailableReason ?? null;
    }
    return null;
  }, [activeConversationId, conversations, isSending, messageRetrieval]);

  const composer = useComposer({
    conversationId: activeConversationId ?? null,
    conversationSpaceId,
    conversationSpaceName,
    isSending,
    isCompacting,
    isChatUnavailable,
    canCompact: Boolean(activeConversationId) && !isCompacting && messages.length > 0,
    onCompact: (conversationId) => void handleCompact(conversationId),
    attachments,
  });
  const { applyFocusDocuments, resolveEffectiveToolPreferences } = composer;
  const { chooseFiles } = attachments;
  useEffect(() => {
    if (autoFocus) composer.textareaRef.current?.focus();
  }, [autoFocus, composer.textareaRef]);
  const { handleChangeSpace, handleSearchGeneral, handleChooseChatModel, handleUseDefault } = useChatSwitchActions({
    activeConversationId,
    applyFocusDocuments,
  });

  const handleCreateEmptyStateConversation = async () => {
    if (isCreatingConversation) return;
    setIsCreatingConversation(true);
    try {
      await createConversation(createDefaultConversationTitle());
    } catch (createError) {
      // The controller's message names the actual fix (an unavailable space,
      // a database error); swallowing it left a dead button. A missing model
      // no longer stops a chat being made: its first turn says so.
      toast.error("Couldn't start a conversation", {
        message: createError instanceof Error ? createError.message : String(createError),
      });
    } finally {
      setIsCreatingConversation(false);
    }
  };

  const lastMessage = messages.length > 0 ? messages[messages.length - 1] : null;
  const canRegenerate = Boolean(
    activeConversationId && !isSending && lastMessage?.role === 'assistant',
  );
  const paletteCommands = useMemo(
    () =>
      chatPaletteCommands({
        activeConversationId,
        activeModelLabel,
        canRegenerate,
        canSwitchModel: chatModelOptions.length > 0,
        downloadedModels,
        forkConversation,
        chooseFiles,
        handleCompact,
        handleSearchGeneral,
        conversationSpaceName,
        isCompacting,
        isScopedToLinkedFiles,
        messageCount: messages.length,
        regenerateResponse,
        resolveEffectiveToolPreferences,
        setIsMemoryOpen,
        modelLabelRef,
      }),
    [
      activeConversationId,
      activeModelLabel,
      canRegenerate,
      chatModelOptions.length,
      downloadedModels,
      forkConversation,
      chooseFiles,
      handleCompact,
      handleSearchGeneral,
      conversationSpaceName,
      isCompacting,
      isScopedToLinkedFiles,
      messages.length,
      regenerateResponse,
      resolveEffectiveToolPreferences,
    ],
  );
  useRegisterPaletteCommands(embedded ? NO_COMMANDS : paletteCommands);

  const visibleError = (showErrorBanner ?? !embedded) ? error : null;

  const latestContextUsed = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      const msg = messages[i];
      if (!msg || msg.role === 'user' || !('id' in msg) || !msg.id) continue;
      const used = messageTurn?.get(msg.id)?.tokens?.contextUsed;
      if (typeof used === 'number' && used > 0) return used;
    }
    return null;
  }, [messages, messageTurn]);

  if (!activeConversationId) {
    return (
      <div className="flex h-full min-h-0 min-w-0 flex-1 flex-col bg-bg">
        <ChatErrorBanner error={visibleError} onDismiss={clearError} />
        <NoConversationOpen
          hasConversations={conversations.some((conversation) => !isBoundChat(conversation))}
          isCreatingConversation={isCreatingConversation}
          onCreate={handleCreateEmptyStateConversation}
        />
      </div>
    );
  }

  const boundEmptyNote =
    !starters && !startersNote && activeConversation && isBoundChat(activeConversation)
      ? activeConversation.reviewId
        ? 'Ask about these changes, or select lines to focus.'
        : activeConversation.explorerRoot
          ? 'Ask about this folder, or select lines in a file.'
          : 'Ask a question to start.'
      : undefined;
  const effectiveStartersNote = startersNote ?? boundEmptyNote;

  const panel = (
    <div
      ref={panelRef}
      data-thread={messages.length > 0 || undefined}
      className="chat-panel relative flex h-full min-h-0 min-w-0 flex-1 flex-col bg-bg"
    >
      {attachments.isDragging && (
        <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center border-2 border-dashed border-[hsl(var(--accent))] bg-bg/80 transition-opacity duration-fast">
          <p className="text-sm text-[hsl(var(--text-secondary))]">
            Drop files to add them to this conversation.
          </p>
        </div>
      )}
      {!embedded && (
        <>
          <ImportFailuresNotice />
          <UtilityModelNotice />
        </>
      )}
      <ChatErrorBanner error={visibleError} onDismiss={clearError} />
      <ConversationMemoryPanel
        conversationId={activeConversationId}
        isOpen={isMemoryOpen}
        onClose={() => setIsMemoryOpen(false)}
        messageContentById={messageContentById}
        onOpenConversation={(id) => {
          setIsMemoryOpen(false);
          void openConversation(id);
        }}
      />
      <ChatThreadRegion
        activeConversationId={activeConversationId}
        messages={messages}
        scrollContainerRef={scrollContainerRef}
        messageListRef={messageListRef}
        shouldAutoScrollRef={shouldAutoScrollRef}
        visibleMessage={visibleMessage}
        freshMessageKeys={freshMessageKeys}
        getMessageKey={getMessageKey}
        getPersistedMessageId={getPersistedMessageId}
        onVisibleIndexChange={handleVisibleMessage}
        onNavigateToMessage={navigateToMessage}
        onNavigateToLatest={navigateToLatest}
        prefersReducedMotion={prefersReducedMotion}
        threadStartsAfter={threadStartsAfter}
        chatModelSeesImages={chatModelSeesImages}
        conversationMeta={conversationMeta}
        starters={starters}
        effectiveStartersNote={effectiveStartersNote}
        startersSpaceId={startersSpaceId}
        onPickStarter={composer.fill}
        compactionRecord={compactionRecord}
        compactionRun={compactionRun}
        onCancelCompaction={(conversationId) => void handleCancelCompaction(conversationId)}
        onDismissCompaction={dismissCompaction}
        scopedSpaceName={isScopedToLinkedFiles ? conversationSpaceName : null}
        onMoveToGeneral={() => void handleSearchGeneral()}
        resolveEffectiveToolPreferences={resolveEffectiveToolPreferences}
      />
      <Composer
        composer={composer}
        attachments={attachments}
        modelNotice={{
          hasChatModel,
          warmupPhase: chatWarmupPhase,
          retrievalUnavailableReason,
          unavailableModel: isUnavailableChatModel(effectiveModel)
            ? { reason: effectiveModel.reason, onUseDefault: () => void handleUseDefault() }
            : null,
        }}
        notice={composerNotice}
        chips={composerChips}
        space={showSpacePicker ? { id: conversationSpaceId, name: conversationSpaceName, onChange: handleAsyncEvent(handleChangeSpace) } : null}
        model={{
          choice: modelChoice,
          effective: effectiveModel,
          defaultOption: defaultModelOption,
          degraded: degradedReason,
          canChoose: chatModelOptions.length > 0,
          onSelect: handleChooseChatModel,
          onUseDefault: handleUseDefault,
          triggerRef: modelLabelRef,
        }}
        isSending={isSending}
        isCompacting={isCompacting}
        isChatUnavailable={isChatUnavailable}
        contextUsed={latestContextUsed}
        onCancel={() => void handleCancel()}
      />
    </div>
  );

  if (embedded) return panel;
  return (
    <ConversationTangents
      key={activeConversationId}
      conversationId={activeConversationId}
      conversationTitle={showHeaderTitle ? activeConversation?.title : undefined}
      chat={ChatPanel}
    >
      {panel}
    </ConversationTangents>
  );
}
