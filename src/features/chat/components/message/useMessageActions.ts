import { useCallback, useContext, useState } from 'react';

import { QueryClientContext } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { messageImages, parseImages } from '@/features/chat/controller/messageMetadata';
import { useActiveModels, useCloudModelCatalogs, useDownloadedModels } from '@/features/model';
import type { ApiClient } from '@/lib/api/api';
import type { ChatModelChoice } from '@/lib/bindings';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import type { GenerationOutcome } from '@/shared/conversations/conversationsStore.types';
import { useSettingsQuery } from '@/shared/settings/useSettingsQuery';
import { toast } from '@/stores/toastStore';
import type { ChatImage, ConversationMessage, DisplayMessage, ToolPreferences } from '@/types/domain/conversation';
import {
  buildChatModelOptions,
  isUnavailableChatModel,
  resolveEffectiveChatOption,
  sameModelRef,
} from '@/utils/chat/chatModelSelection';
import { createDefaultConversationTitle } from '@/utils/chat/conversationTitles';
import { plainTextOf } from '@/utils/chat/replyPieces';

/**
 * What to say about a regenerate that failed.
 *
 * A cancelled turn is not a failure and never reaches here — only `'failed'`
 * hands the question back through the composer, so only `'failed'` may say so.
 */
const DEFAULT_CHOICE: ChatModelChoice = { kind: 'default' };

function regenerateFailureMessage(
  outcome: Exclude<GenerationOutcome, 'answered' | 'cancelled'>,
  restoredInThread = false
): string {
  if (outcome === 'busy') return 'This conversation is still answering.';
  if (restoredInThread) return 'Your question stayed in the thread. Check the error below it to try again.';
  return 'Your question is back in the composer.';
}

function stringArrayField(record: Record<string, unknown>, key: string): string[] | undefined {
  const raw = record[key];
  if (!Array.isArray(raw)) return undefined;
  const values = raw.filter((item): item is string => typeof item === 'string' && item.length > 0);
  return values.length > 0 ? values : undefined;
}

function extractMessageAttachments(message: DisplayMessage): {
  attachmentNames?: string[];
  attachmentDocumentIds?: string[];
  pictures: ChatImage[];
} {
  let attachmentNames: string[] | undefined;
  let attachmentDocumentIds: string[] | undefined;
  if ('metadata' in message && message.metadata) {
    try {
      const parsed: unknown = JSON.parse(message.metadata);
      if (parsed && typeof parsed === 'object') {
        const record = parsed as Record<string, unknown>;
        attachmentNames = stringArrayField(record, 'attachments');
        attachmentDocumentIds = stringArrayField(record, 'attachmentDocumentIds');
      }
    } catch {
      // Malformed historical metadata
    }
  }
  return {
    attachmentNames,
    attachmentDocumentIds,
    pictures: messageImages(message),
  };
}

async function restageMessagePictures(
  api: ApiClient,
  targetConversationId: string,
  pictures: readonly ChatImage[],
): Promise<ChatImage[]> {
  if (pictures.length === 0) return [];
  const restaged: ChatImage[] = [];
  for (const picture of pictures) {
    try {
      const result = await api.restageMessageImage(targetConversationId, picture.id);
      if (result.ok) {
        restaged.push(...parseImages([result.data]));
      }
    } catch {
      // A missing or unreadable picture should not block resending the edited text.
    }
  }
  return restaged;
}

/** What a message's actions do, and whether it is being edited: copy, reference, delete, regenerate, branch and edit. */
export function useMessageActions({
  message,
  messageId,
  conversationId,
  conversationSpaceId,
  previousMessageId,
  activeConversationId,
  isMessageBookmarked,
  normalizedMarkdownContent,
  resolveEffectiveToolPreferences,
}: {
  message: DisplayMessage;
  messageId: string | undefined;
  conversationId: string | undefined;
  conversationSpaceId: string | null;
  previousMessageId: string | undefined;
  activeConversationId: string | null;
  isMessageBookmarked: boolean;
  normalizedMarkdownContent: string;
  resolveEffectiveToolPreferences?: () => ToolPreferences;
}) {
  const api = useApi();
  const queryClient = useContext(QueryClientContext);
  const [isEditing, setIsEditing] = useState(false);
  const [isDeleteDialogOpen, setIsDeleteDialogOpen] = useState(false);
  const bookmarkMessage = useConversationsStore((s) => s.bookmarkMessage);
  const unbookmarkMessage = useConversationsStore((s) => s.unbookmarkMessage);
  const deleteMessage = useConversationsStore((s) => s.deleteMessage);
  const regenerateResponse = useConversationsStore((s) => s.regenerateResponse);
  const truncateAfter = useConversationsStore((s) => s.truncateAfter);
  const forkConversation = useConversationsStore((s) => s.forkConversation);
  const sendMessage = useConversationsStore((s) => s.sendMessage);
  const createConversation = useConversationsStore((s) => s.createConversation);
  const setConversationModelChoice = useConversationsStore((s) => s.setConversationModelChoice);
  const conversationMessages = useConversationsStore(
    (s) => s.conversations.find((conversation) => conversation.id === conversationId)?.messages
  );
  const modelChoice = useConversationsStore(
    (s) => s.conversations.find((conversation) => conversation.id === conversationId)?.modelChoice
  );

  const isFailedUserInThread = useCallback(
    (targetId: string) => {
      const latest =
        queryClient?.getQueryData<ConversationMessage[]>(conversationKeys.messages(targetId)) ??
        conversationMessages;
      const last = latest?.[latest.length - 1];
      return last?.role === 'user' && last.status === 'failed';
    },
    [conversationMessages, queryClient]
  );

  const { downloadedModels } = useDownloadedModels();
  const { activeModels } = useActiveModels();
  const { catalogs } = useCloudModelCatalogs(false);
  const { data: settings } = useSettingsQuery();

  const handleCopy = async () => {
    await navigator.clipboard.writeText(normalizedMarkdownContent);
  };

  const handleBookmarkToggle = async () => {
    if (!activeConversationId || !messageId) return;

    if (isMessageBookmarked) {
      await unbookmarkMessage(activeConversationId, messageId);
      return;
    }

    const compact = plainTextOf(message).replace(/\s+/g, ' ').trim();
    const title = compact.length > 80 ? `${compact.slice(0, 80)}...` : compact;
    if (!(await bookmarkMessage(activeConversationId, messageId, title || null, null))) return;
    // Say where it went and what it is for; a silent save teaches nothing.
    toast.success('Saved', { message: 'Sourcework will use this in future answers.' });
  };

  const handleRegenerate = useCallback(async () => {
    if (!conversationId) return;
    const outcome = await regenerateResponse(conversationId);
    if (outcome === 'answered' || outcome === 'cancelled') return;
    // Only put-back failures copy text into the composer; when the failed
    // bubble remained in the thread, point the reader there instead.
    toast.error("Couldn't regenerate", {
      message: regenerateFailureMessage(outcome, isFailedUserInThread(conversationId)),
    });
  }, [conversationId, isFailedUserInThread, regenerateResponse]);

  /**
   * Answer this question again with another model, once. Nothing is switched:
   * the chat keeps its own model and Settings keeps the default, so there is
   * nothing to switch back. A good answer can become the chat's model in one
   * click.
   */
  const handleTryWithModel = useCallback(
    async (modelId: string, modelLabel: string) => {
      if (!conversationId) return;
      const option = buildChatModelOptions(settings?.llm, downloadedModels, catalogs, activeModels).find((o) => o.id === modelId);
      if (!option) {
        toast.error("Couldn't regenerate", {
          message: `${modelLabel} is no longer available. Pick another model.`,
        });
        return;
      }

      const outcome = await regenerateResponse(conversationId, { model: option.ref });
      if (outcome === 'cancelled') {
        // You stopped it. That is not an error, and it is not an answer.
        toast.info(`Stopped ${modelLabel}`, {
          message: "You stopped the answer. This chat's model is unchanged.",
        });
        return;
      }
      if (outcome !== 'answered') {
        toast.error("Couldn't regenerate", {
          message: regenerateFailureMessage(outcome, isFailedUserInThread(conversationId)),
        });
        return;
      }

      // Offer to keep it only when it is not what this chat already uses.
      const current = resolveEffectiveChatOption(modelChoice ?? DEFAULT_CHOICE, settings?.llm, downloadedModels, catalogs, activeModels);
      const isChatsModel = current !== null && !isUnavailableChatModel(current) && sameModelRef(current.ref, option.ref);
      toast.success(
        `Answered with ${modelLabel}`,
        isChatsModel
          ? undefined
          : {
              action: {
                label: `Use ${modelLabel} for this chat`,
                onClick: () => {
                  void setConversationModelChoice(conversationId, { kind: 'explicit', model: option.ref })
                    .then(() => toast.success(`This chat now uses ${modelLabel}`))
                    .catch((error: unknown) =>
                      toast.error("Couldn't change this chat's model", {
                        message: error instanceof Error ? error.message : String(error),
                      })
                    );
                },
              },
            }
      );
    },
    [conversationId, downloadedModels, catalogs, activeModels, isFailedUserInThread, modelChoice, regenerateResponse, setConversationModelChoice, settings?.llm]
  );

  const handleBranch = useCallback(async () => {
    if (!conversationId || !messageId) return;
    const newId = await forkConversation(conversationId, messageId);
    if (newId) {
      toast.success('Branched', { message: "You're in the new conversation." });
    }
  }, [conversationId, messageId, forkConversation]);

  const sendWithEditContext = useCallback(
    async (
      value: string,
      targetConversationId: string,
      toolPreferences: ToolPreferences | undefined,
      attachmentNames: string[] | undefined,
      attachmentDocumentIds: string[] | undefined,
      attachmentImages: ChatImage[] | undefined,
    ) => {
      if (
        toolPreferences === undefined &&
        attachmentNames === undefined &&
        attachmentDocumentIds === undefined &&
        attachmentImages === undefined
      ) {
        await sendMessage(value, targetConversationId);
        return;
      }
      if (
        attachmentNames === undefined &&
        attachmentDocumentIds === undefined &&
        attachmentImages === undefined
      ) {
        await sendMessage(value, targetConversationId, toolPreferences);
        return;
      }
      await sendMessage(
        value,
        targetConversationId,
        toolPreferences,
        attachmentNames,
        attachmentDocumentIds,
        attachmentImages,
      );
    },
    [sendMessage],
  );

  const handleEditSend = useCallback(
    async (value: string) => {
      if (!conversationId || !messageId) return;
      setIsEditing(false);
      const { attachmentNames, attachmentDocumentIds, pictures } = extractMessageAttachments(message);
      const effectiveToolPreferences = resolveEffectiveToolPreferences?.();
      // Restage attached pictures before truncating, because truncateAfter
      // deletes the old message and sweeps unclaimed picture files.
      const restagedImages = await restageMessagePictures(api, conversationId, pictures);
      const truncated = await truncateAfter(conversationId, messageId, true);
      if (!truncated) {
        if (restagedImages.length > 0) {
          void api.releaseMessageImages(
            conversationId,
            restagedImages.map((image) => image.id),
          );
        }
        return;
      }
      await sendWithEditContext(
        value,
        conversationId,
        effectiveToolPreferences,
        attachmentNames,
        attachmentDocumentIds,
        restagedImages.length > 0 ? restagedImages : undefined,
      );
    },
    [
      api,
      conversationId,
      message,
      messageId,
      resolveEffectiveToolPreferences,
      sendWithEditContext,
      truncateAfter,
    ]
  );

  const handleEditSendAsBranch = useCallback(
    async (value: string) => {
      if (!conversationId) return;
      setIsEditing(false);
      const { attachmentNames, attachmentDocumentIds, pictures } = extractMessageAttachments(message);
      const effectiveToolPreferences = resolveEffectiveToolPreferences?.();
      // No previous message means this is the first turn: a fork of nothing is
      // a new conversation, so make one rather than copying the whole thread.
      // Either way the branch stays in this conversation's space. A fork copies
      // it; a new conversation would otherwise take whatever the sidebar has
      // selected, and the branch would then search a different library.
      const branchId = previousMessageId
        ? await forkConversation(conversationId, previousMessageId)
        : await createConversation(createDefaultConversationTitle(), conversationSpaceId);
      if (!branchId) return;
      const restagedImages = await restageMessagePictures(api, branchId, pictures);
      await sendWithEditContext(
        value,
        branchId,
        effectiveToolPreferences,
        attachmentNames,
        attachmentDocumentIds,
        restagedImages.length > 0 ? restagedImages : undefined,
      );
      toast.success('Branched', { message: "You're in the new conversation." });
    },
    [
      api,
      conversationId,
      conversationSpaceId,
      createConversation,
      forkConversation,
      message,
      previousMessageId,
      resolveEffectiveToolPreferences,
      sendWithEditContext,
    ]
  );

  const requestDeleteMessage = useCallback(() => {
    if (!messageId || !('conversationId' in message)) return;
    setIsDeleteDialogOpen(true);
  }, [message, messageId]);

  const cancelDeleteMessage = useCallback(() => {
    setIsDeleteDialogOpen(false);
  }, []);

  const confirmDeleteMessage = useCallback(async () => {
    if (!messageId || !('conversationId' in message)) return;
    await deleteMessage(message.conversationId, messageId);
  }, [deleteMessage, message, messageId]);

  return {
    isEditing,
    setIsEditing,
    isDeleteDialogOpen,
    modelChoice: modelChoice ?? DEFAULT_CHOICE,
    handleCopy,
    handleBookmarkToggle,
    handleRegenerate,
    handleTryWithModel,
    handleBranch,
    handleEditSend,
    handleEditSendAsBranch,
    requestDeleteMessage,
    cancelDeleteMessage,
    confirmDeleteMessage,
  };
}
