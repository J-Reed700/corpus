import { useCallback, useEffect, useMemo, useRef, useState, type ClipboardEvent, type FormEvent, type KeyboardEvent } from 'react';

import { FileText } from 'lucide-react';

import { useApi } from '@/contexts/ApiContext';
import type { SuggestItem } from '@/features/chat/components/composer/ComposerSuggest';
import { describeFocus } from '@/features/chat/components/composer/FocusChips';
import type { ModeChipId } from '@/features/chat/components/composer/ModeChips';
import { matchSlashCommands, parseSlashSubmission } from '@/features/chat/components/composer/slashCommands';
import type { ComposerModeState, SlashCommandId } from '@/features/chat/components/composer/slashCommands';
import { replaceTrigger } from '@/features/chat/components/composer/suggestTrigger';
import type { SuggestTrigger } from '@/features/chat/components/composer/suggestTrigger';
import { useComposerSuggest } from '@/features/chat/components/composer/useComposerSuggest';
import { useRefocusAfterTurn } from '@/features/chat/components/composer/useRefocusAfterTurn';
import type { AttachmentImport } from '@/features/chat/hooks/useAttachmentImport';
import { useComposerToolPreferences } from '@/features/chat/hooks/useComposerToolPreferences';
import { useSpaceDocuments } from '@/features/chat/hooks/useSpaceDocuments';
import { attachPictures, isPicturePath, useStagedPicturesStore } from '@/features/chat/images/stagedPictures';
import { useModelWarmupStore } from '@/features/model';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import type { GenerationOutcome } from '@/shared/conversations/conversationsStore.types';
import { conversationDraftKey, useDraft } from '@/shared/drafts/drafts';
import { useSettingsQuery } from '@/shared/settings/useSettingsQuery';
import type { CustomToolSettings } from '@/types';
import type { ChatImage } from '@/types/domain/conversation';
import { voidAsync } from '@/utils/ui/promiseHandlers';

export interface QueuedFollowUp {
  id: string;
  text: string;
}

const MIME_TO_EXT: Record<string, 'png' | 'jpg' | 'gif' | 'webp'> = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/jpg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
};

let pastedImageCounter = 0;

function makeHexId(): string {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    const seed = Date.now() + ++pastedImageCounter;
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = (seed + i * 31) & 0xff;
    }
  }
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

async function readImageDimensions(file: File): Promise<{ width: number; height: number }> {
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(file);
      const dims = { width: Math.max(1, bitmap.width), height: Math.max(1, bitmap.height) };
      bitmap.close?.();
      return dims;
    } catch {
      // Fallback for headless/test environments.
    }
  }
  return { width: 800, height: 600 };
}

interface ComposerOptions {
  conversationId: string | null;
  /** The space the conversation searches, and its name, for `@` and the placeholder. */
  conversationSpaceId: string | null;
  conversationSpaceName: string | null;
  isSending: boolean;
  isCompacting: boolean;
  isChatUnavailable: boolean;
  /** Whether `/compact` has anything to fold. */
  canCompact: boolean;
  onCompact: (_conversationId: string) => void;
  /** Optional quick-command callbacks for `/new`, `/model`, `/space`. */
  onNewConversation?: () => void;
  onOpenModelPicker?: () => void;
  onOpenSpacePicker?: () => void;
  canSwitchModel?: boolean;
  canSwitchSpace?: boolean;
  attachments: Pick<AttachmentImport, 'staged' | 'importStaged' | 'takePictures'> &
    Partial<Pick<AttachmentImport, 'isImporting' | 'cancelImport'>>;
}

/**
 * The composer's state: the draft, the switches a turn goes out with, the
 * documents it is pinned to and the `/` and `@` menu. Everything a turn sends
 * is decided here; the panel around it only lays it out.
 */
export function useComposer({
  conversationId,
  conversationSpaceId,
  conversationSpaceName,
  isSending,
  isCompacting,
  isChatUnavailable,
  canCompact,
  onCompact,
  onNewConversation,
  onOpenModelPicker,
  onOpenSpacePicker,
  canSwitchModel = true,
  canSwitchSpace = true,
  attachments,
}: ComposerOptions) {
  const api = useApi();
  const conversations = useConversationsStore((state) => state.conversations);
  const spaces = useConversationsStore((state) => state.spaces);
  const composerDraft = useConversationsStore((state) => state.composerDraft);
  const setComposerDraft = useConversationsStore((state) => state.setComposerDraft);
  const sendMessage = useConversationsStore((state) => state.sendMessage);
  const settings = useSettingsQuery().data;
  const customTools = useMemo<CustomToolSettings[]>(
    () => (settings?.llm.customTools ?? [])
      .filter((tool) => tool.enabled && tool.name.trim().length > 0)
      .sort((a, b) => a.name.localeCompare(b.name)),
    [settings],
  );

  // Kept per conversation, so leaving the pane or the chat does not lose it.
  const [input, setInput] = useDraft(conversationId ? conversationDraftKey(conversationId) : null);
  const [isControlsOpen, setIsControlsOpen] = useState(false);
  const [isImportingAttachments, setIsImportingAttachments] = useState(false);
  const [queuedMessages, setQueuedMessages] = useState<QueuedFollowUp[]>([]);
  const importingAttachmentsRef = useRef(false);
  const dispatchingQueueRef = useRef(false);
  const importAttemptRef = useRef(0);
  const conversationIdRef = useRef(conversationId);
  conversationIdRef.current = conversationId;
  const [mentionQuery, setMentionQuery] = useState<string | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    importAttemptRef.current += 1;
    importingAttachmentsRef.current = false;
    dispatchingQueueRef.current = false;
    setIsImportingAttachments(false);
    setQueuedMessages([]);
  }, [conversationId]);
  // Typing is never blocked during a turn (a turn can run for many minutes);
  // only submitting is, in handleSubmit.
  useRefocusAfterTurn(isSending, textareaRef);

  useEffect(() => {
    if (textareaRef.current) {
      textareaRef.current.style.height = 'auto';
      textareaRef.current.style.height = `${textareaRef.current.scrollHeight}px`;
    }
  }, [input]);

  const {
    toolPreferences,
    focusDocuments,
    enabledToolSet,
    applyFocusDocuments,
    toggleKnowledgeBase,
    toggleStrictSources,
    toggleWebTools,
    toggleWikiTools,
    toggleDeepResearch,
    toggleCustomTool,
    handleTurnModeChange,
    resolveEffectiveToolPreferences,
    turnMode,
    wikipediaEnabled,
    enabledCustomToolNames,
  } = useComposerToolPreferences({ conversationId, conversations, spaces, customTools });

  /** What the switches are set to now: the chips and the slash rows read this. */
  const composerMode: ComposerModeState = {
    turnMode,
    knowledgeBase: Boolean(toolPreferences.knowledgeBase),
    strictSources: Boolean(toolPreferences.strictSources),
    webSearch: Boolean(toolPreferences.webSearch),
    wikipedia: wikipediaEnabled,
    deepResearch: Boolean(toolPreferences.deepResearchMode),
    canCompact,
    canSwitchModel: canSwitchModel && Boolean(onOpenModelPicker),
    canSwitchSpace: canSwitchSpace && Boolean(onOpenSpacePicker),
  };

  /** A command flips exactly what its twin in the gear popover flips. */
  const runSlashCommand = (id: SlashCommandId) => {
    switch (id) {
      case 'deep':
        toggleDeepResearch();
        break;
      case 'docs':
        toggleKnowledgeBase();
        break;
      case 'strict':
        toggleStrictSources();
        break;
      case 'web':
        toggleWebTools();
        break;
      case 'wiki':
        toggleWikiTools();
        break;
      case 'auto':
        handleTurnModeChange('auto');
        break;
      case 'followup':
        handleTurnModeChange('followup');
        break;
      case 'query':
        handleTurnModeChange('query');
        break;
      case 'compact':
        if (conversationId) onCompact(conversationId);
        break;
      case 'new':
        onNewConversation?.();
        break;
      case 'model':
        onOpenModelPicker?.();
        break;
      case 'space':
        onOpenSpacePicker?.();
        break;
    }
  };

  const removeMode = (id: ModeChipId) => {
    switch (id) {
      case 'turn':
        handleTurnModeChange('auto');
        break;
      case 'docs':
        toggleKnowledgeBase();
        break;
      case 'strict':
        toggleStrictSources();
        break;
      case 'web':
        toggleWebTools();
        break;
      case 'wiki':
        toggleWikiTools();
        break;
      case 'deep':
        toggleDeepResearch();
        break;
    }
  };

  /** Sends `message` with what is waiting to join it; `accepted` runs once it is going. */
  const sendTurn = async (message: string, accepted?: () => void): Promise<GenerationOutcome | undefined> => {
    if (importingAttachmentsRef.current || isImportingAttachments || attachments.isImporting) {
      return undefined;
    }
    const targetConversationId = conversationId;
    // Staged files join the conversation *with* this message: import them
    // first so the turn can already draw on them, and let the message carry
    // their names and ids. The names draw the chips; the ids are what makes
    // the turn actually read the files, so a send that has one without the
    // other is a file the answer will not have seen. A total import failure
    // aborts the send with the draft intact — sending without the files would
    // answer the wrong question.
    let attachmentNames: string[] | undefined;
    let attachmentDocumentIds: string[] | undefined;
    if (attachments.staged.length > 0) {
      const attemptId = ++importAttemptRef.current;
      importingAttachmentsRef.current = true;
      setIsImportingAttachments(true);
      try {
        const imported = await attachments.importStaged();
        if (imported === null) return undefined;
        // If the user switched conversations while the import was in flight,
        // do not fire the turn against the new conversation or clear its draft.
        if (conversationIdRef.current !== targetConversationId) return undefined;
        if (imported.names.length > 0) attachmentNames = imported.names;
        if (imported.documentIds.length > 0) attachmentDocumentIds = imported.documentIds;
      } finally {
        if (importAttemptRef.current === attemptId) {
          importingAttachmentsRef.current = false;
          setIsImportingAttachments(false);
        }
      }
    }
    // Pictures are already stored; the send claims them by id.
    const pictures = attachments.takePictures();

    accepted?.();

    try {
      const outcome = await sendMessage(
        message,
        targetConversationId,
        resolveEffectiveToolPreferences(),
        attachmentNames,
        attachmentDocumentIds,
        pictures.length > 0 ? pictures : undefined
      );
      if (
        pictures.length > 0 &&
        targetConversationId &&
        (outcome === 'busy' || outcome === undefined)
      ) {
        useStagedPicturesStore.getState().add(targetConversationId, pictures);
      }
      return outcome;
    } catch (error) {
      if (pictures.length > 0 && targetConversationId) {
        useStagedPicturesStore.getState().add(targetConversationId, pictures);
      }
      throw error;
    }
  };

  const removeQueuedMessage = useCallback((id: string) => {
    setQueuedMessages((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const clearQueuedMessages = useCallback(() => {
    setQueuedMessages([]);
  }, []);

  /**
   * Auto-dispatch the next queued follow-up message as soon as the active
   * stream settles and the composer is ready.
   */
  const sendTurnRef = useRef(sendTurn);
  sendTurnRef.current = sendTurn;
  useEffect(() => {
    if (
      isSending ||
      isCompacting ||
      isChatUnavailable ||
      isImportingAttachments ||
      attachments.isImporting ||
      !conversationId ||
      queuedMessages.length === 0 ||
      dispatchingQueueRef.current
    ) {
      return;
    }
    const [next, ...rest] = queuedMessages;
    if (!next) return;
    dispatchingQueueRef.current = true;
    setQueuedMessages(rest);
    void sendTurnRef.current(next.text)
      .catch(() => {
        // Store handles error reporting; leave remaining queue intact.
      })
      .finally(() => {
        dispatchingQueueRef.current = false;
      });
  }, [
    attachments.isImporting,
    conversationId,
    isChatUnavailable,
    isCompacting,
    isImportingAttachments,
    isSending,
    queuedMessages,
  ]);

  const handlePaste = useCallback(
    (event: ClipboardEvent<HTMLTextAreaElement>) => {
      if (!conversationId) return;
      const clipboard = event.clipboardData;
      if (!clipboard) return;

      const imageFiles: File[] = [];
      if (clipboard.items && clipboard.items.length > 0) {
        for (const item of Array.from(clipboard.items)) {
          if (item.kind === 'file' && item.type.startsWith('image/')) {
            const file = item.getAsFile();
            if (file) imageFiles.push(file);
          }
        }
      } else if (clipboard.files && clipboard.files.length > 0) {
        for (const file of Array.from(clipboard.files)) {
          if (file.type.startsWith('image/')) imageFiles.push(file);
        }
      }

      if (imageFiles.length === 0) return;
      event.preventDefault();

      const localPaths: string[] = [];
      const blobFiles: File[] = [];
      for (const file of imageFiles) {
        const nativePath = (file as File & { path?: string }).path;
        if (typeof nativePath === 'string' && isPicturePath(nativePath)) {
          localPaths.push(nativePath);
        } else {
          blobFiles.push(file);
        }
      }

      if (localPaths.length > 0) {
        void attachPictures(conversationId, localPaths, api);
      }

      if (blobFiles.length > 0) {
        const targetId = conversationId;
        void Promise.all(
          blobFiles.map(async (file): Promise<ChatImage> => {
            const ext = MIME_TO_EXT[file.type.toLowerCase()] ?? 'png';
            const id = makeHexId();
            const dims = await readImageDimensions(file);
            const name = file.name?.trim() ? file.name : `Screenshot.${ext}`;
            return {
              id,
              ref: `att-${++pastedImageCounter}`,
              fileName: `${id}.${ext}`,
              mime: file.type || `image/${ext}`,
              width: dims.width,
              height: dims.height,
              byteSize: file.size,
              caption: name,
              sourceUrl: null,
              sourceTitle: null,
              origin: 'attachment',
              license: null,
              attribution: null,
              originalName: name,
            };
          }),
        ).then((staged) => {
          if (conversationIdRef.current !== targetId) return;
          useStagedPicturesStore.getState().add(targetId, staged);
        });
      }
    },
    [api, conversationId],
  );

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (
      !input.trim() ||
      isImportingAttachments ||
      importingAttachmentsRef.current ||
      attachments.isImporting ||
      !conversationId
    ) {
      return;
    }
    // Block submit while warming up or before chat model downloads.
    if (useModelWarmupStore.getState().chat.phase === 'started') return;
    if (isChatUnavailable) return;

    const message = input.trim();

    // A message that is nothing but a command runs the command instead of being
    // sent. /compact was the first of these — a bare regex here that nothing on
    // screen mentioned — and every command in the menu now comes through the
    // same door, typed or picked.
    const typedCommand = parseSlashSubmission(message);
    if (typedCommand) {
      if (isSending && typedCommand === 'compact') return;
      setInput('');
      if (textareaRef.current) {
        textareaRef.current.style.height = 'auto';
      }
      runSlashCommand(typedCommand);
      return;
    }
    // Compacting rewrites the context the next turn reads; the draft keeps
    // until it is done.
    if (isCompacting) return;

    // While a response is streaming, queue the follow-up so the user can keep
    // thinking and have it dispatch automatically as soon as the stream ends.
    if (isSending) {
      const id =
        typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
          ? crypto.randomUUID()
          : `queued-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      setQueuedMessages((prev) => [...prev, { id, text: message }]);
      setInput('');
      if (textareaRef.current) {
        textareaRef.current.style.height = 'auto';
      }
      return;
    }

    await sendTurn(message, () => {
      setInput('');
      if (textareaRef.current) {
        textareaRef.current.style.height = 'auto';
      }
    });
  };

  /**
   * Sends what was said aloud as a turn, leaving the draft as it is. Resolves
   * with how the turn ended, or with `undefined` when the chat can't take it.
   */
  const sendSpoken = (message: string): Promise<GenerationOutcome | undefined> => {
    const warming = useModelWarmupStore.getState().chat.phase === 'started';
    if (
      !conversationId ||
      warming ||
      isChatUnavailable ||
      isCompacting ||
      isImportingAttachments ||
      importingAttachmentsRef.current ||
      attachments.isImporting
    ) {
      return Promise.resolve(undefined);
    }
    return sendTurn(message);
  };

  // `@` may only ever offer documents this conversation can read — its own
  // space and its own attachments, never the sidebar's selection, which is a
  // different chat's business.
  const { documents: mentionDocuments, isLoading: isLoadingMentions } = useSpaceDocuments(
    conversationSpaceId,
    conversationId,
    mentionQuery
  );

  const focusedIds = new Set(focusDocuments.map((document) => document.documentId));

  const resolveSuggestItems = (trigger: SuggestTrigger): SuggestItem[] => {
    if (trigger.kind === 'slash') {
      return matchSlashCommands(trigger.query, composerMode).map((command) => ({
        id: command.id,
        label: `/${command.token}`,
        description: command.description,
        state: command.state(composerMode),
        icon: command.icon,
      }));
    }

    if (trigger.query !== mentionQuery) return [];
    return mentionDocuments
      .filter((document) => !focusedIds.has(document.documentId))
      .map((document) => ({
        id: document.documentId,
        label: document.fileName,
        description: document.category ?? 'In this space',
        state: null,
        icon: FileText,
      }));
  };

  const handleAcceptSuggestion = (item: SuggestItem, trigger: SuggestTrigger) => {
    if (trigger.kind === 'slash') {
      // The slash token was the way in, not part of the question.
      const next = replaceTrigger(input, trigger, '');
      setInput(next.value);
      const textarea = textareaRef.current;
      if (textarea) {
        requestAnimationFrame(() => {
          textarea.focus();
          textarea.setSelectionRange(next.caret, next.caret);
          suggest.syncCaret(textarea);
        });
      }
      runSlashCommand(item.id as SlashCommandId);
      return;
    }

    const picked = mentionDocuments.find((document) => document.documentId === item.id);
    // Preserve an inline `@Title ` reference token in the prompt while also
    // pinning the document in FocusChips so both human and model see it clearly.
    const replacement = picked ? `@${picked.fileName} ` : '';
    const next = replaceTrigger(input, trigger, replacement);
    setInput(next.value);
    const textarea = textareaRef.current;
    if (textarea) {
      requestAnimationFrame(() => {
        textarea.focus();
        textarea.setSelectionRange(next.caret, next.caret);
        suggest.syncCaret(textarea);
      });
    }

    if (picked && !focusedIds.has(picked.documentId)) {
      applyFocusDocuments([...focusDocuments, picked]);
    }
  };

  const suggest = useComposerSuggest({
    value: input,
    textareaRef,
    resolveItems: resolveSuggestItems,
    // The list a keystroke behind is still the list: keep it open rather than
    // blinking shut between the `@` and its answer.
    isBusy: (trigger) =>
      trigger.kind === 'mention' && (isLoadingMentions || trigger.query !== mentionQuery),
    onAccept: handleAcceptSuggestion,
  });

  // The lookup follows the trigger the popup found, one render behind it.
  const activeMention = suggest.trigger?.kind === 'mention' ? suggest.trigger.query : null;
  useEffect(() => {
    setMentionQuery(activeMention);
  }, [activeMention]);

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // An IME sends Enter to commit a candidate. That Enter is not an accept and
    // it is certainly not a send.
    if (e.nativeEvent.isComposing) return;
    if (suggest.handleKeyDown(e)) return;
    if (e.key === 'Enter' && !e.shiftKey && !(e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      voidAsync(() => handleSubmit(e))();
    } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      voidAsync(() => handleSubmit(e))();
    }
  };

  // Model state lives in the notice below the composer, not in the placeholder.
  // A chat pinned to two documents says so instead: that decides the answer.
  const focusLabel =
    focusDocuments.length > 0 ? describeFocus(focusDocuments.length, conversationSpaceName) : null;
  const placeholder =
    focusLabel ??
    (turnMode === 'followup'
      ? 'Follow up'
      : turnMode === 'query'
        ? 'Search sources and answer'
        : 'Ask anything');

  // Deep links and failed regenerations hand the composer its text this way.
  useEffect(() => {
    if (!composerDraft) return;
    setInput(composerDraft);
    setComposerDraft(null);
    textareaRef.current?.focus();
  }, [composerDraft, setComposerDraft, setInput]);

  /** Put a question in the draft, ready to edit or send. */
  const fill = useCallback((question: string) => {
    setInput(question);
    textareaRef.current?.focus();
  }, [setInput]);

  return {
    conversationId,
    input,
    setInput,
    fill,
    textareaRef,
    placeholder,
    focusLabel,
    toolPreferences,
    resolveEffectiveToolPreferences,
    customTools,
    enabledToolSet,
    enabledCustomToolNames,
    turnMode,
    composerMode,
    focusDocuments,
    applyFocusDocuments,
    isControlsOpen,
    setIsControlsOpen,
    handleTurnModeChange,
    toggleKnowledgeBase,
    toggleStrictSources,
    toggleWebTools,
    toggleWikiTools,
    toggleDeepResearch,
    toggleCustomTool,
    removeMode,
    suggest,
    isImportingAttachments,
    queuedMessages,
    removeQueuedMessage,
    clearQueuedMessages,
    handlePaste,
    handleKeyDown,
    handleSubmit,
    sendSpoken,
  };
}

export type ComposerState = ReturnType<typeof useComposer>;
