import { useCallback, useEffect, useRef } from 'react';

import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { useApi } from '@/contexts/ApiContext';
import { useStagedPicturesStore } from '@/features/chat/images/stagedPictures';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import type { ChatResponse, ChatStreamEventDto } from '@/lib/bindings';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { isBoundChat } from '@/shared/conversations/boundChats';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import type { GenerationOutcome, RegenerateOptions } from '@/shared/conversations/conversationsStore.types';
import { conversationDraftKey, readDraft, setDraft } from '@/shared/drafts/drafts';
import type { ApiResult } from '@/types';
import { ErrorCode } from '@/types/api/errorCodes';
import type {
  ChatImage, Conversation, ConversationMessage, OptimisticMessage, RetrievalTrace, ToolPreferences, TurnStep,
} from '@/types/domain/conversation';
import { extendReply, writtenOf, type ReplyPiece } from '@/utils/chat/replyPieces';
import { createFrameBatcher } from '@/utils/ui/frameBatcher';

import { isScopedConversation, setUiError } from './conversationActionHelpers';
import { markVerificationInterrupted, mergeStep, VERIFICATION_WAIT_MS } from './messageMetadata';
import { prepareOptimisticMessages } from './optimisticMessages';
import { withSurfaceFocus } from './turnFocus';
import {
  adoptTurnResponse,
  applyTurnStreamPayload,
  beginOptimisticTurn,
  clearInFlightTurnState,
  findLastMessageByRole,
  reconcileCancelledTurn,
  reconcileFailedTurn,
  type StreamEventState,
} from './turnLifecycleHelpers';

import type { ConversationCleanupReason, ConversationLifecycleRegistry } from './lifecycleRegistry';
import type { QueryClient } from '@tanstack/react-query';

/** Native animation-frame coalescing (0ms artificial throttle) for 60/120fps streaming. */
const STREAM_COMMIT_INTERVAL_MS = 0;

type LlmStreamSubscriber = (payload: ChatStreamEventDto) => void;

const llmStreamSubscribers = new Map<string, LlmStreamSubscriber>();
let llmStreamListening: Promise<UnlistenFn> | null = null;
let llmStreamResolvedUnlisten: UnlistenFn | null = null;

/**
 * Multiplexes all active LLM stream turns through ONE singleton `'llm-stream'`
 * window listener routed in O(1) by `requestId`. Attaches on first active turn
 * and detaches synchronously when the last subscriber leaves.
 */
async function subscribeLlmStream(
  requestId: string,
  handler: LlmStreamSubscriber,
): Promise<() => void> {
  llmStreamSubscribers.set(requestId, handler);
  if (!llmStreamListening) {
    const promise = listen<ChatStreamEventDto>('llm-stream', (event) => {
      const target = llmStreamSubscribers.get(event.payload.requestId);
      target?.(event.payload);
    }).then((unlistenFn) => {
      if (llmStreamListening === promise) {
        llmStreamResolvedUnlisten = unlistenFn;
      } else {
        unlistenFn();
      }
      return unlistenFn;
    }).catch((err: unknown) => {
      if (llmStreamListening === promise) {
        llmStreamListening = null;
        llmStreamResolvedUnlisten = null;
      }
      throw err;
    });
    llmStreamListening = promise;
  }

  try {
    await llmStreamListening;
  } catch (err) {
    llmStreamSubscribers.delete(requestId);
    throw err;
  }

  let active = true;
  return () => {
    if (!active) return;
    active = false;
    llmStreamSubscribers.delete(requestId);
    if (llmStreamSubscribers.size > 0) return;
    if (llmStreamResolvedUnlisten) {
      const fn = llmStreamResolvedUnlisten;
      llmStreamResolvedUnlisten = null;
      llmStreamListening = null;
      fn();
    } else if (llmStreamListening) {
      const pending = llmStreamListening;
      llmStreamListening = null;
      void pending.then((fn) => fn()).catch(() => {});
    }
  };
}

function getCachedConversations(queryClient: QueryClient): Conversation[] {
  const { selectedSpaceId, filterMode, searchQuery } = conversationUiStore.getState();
  return queryClient.getQueryData<Conversation[]>(
    conversationKeys.list({ spaceId: selectedSpaceId, filterMode, searchQuery }),
  ) ?? [];
}

function findCachedConversation(queryClient: QueryClient, id: string): Conversation | undefined {
  return queryClient.getQueryData<Conversation>(conversationKeys.detail(id))
    ?? getCachedConversations(queryClient).find(conversation => conversation.id === id);
}

interface TurnLifecycleDependencies {
  queryClient: QueryClient;
  invalidateLists: () => Promise<void>;
  lifecycle: ConversationLifecycleRegistry;
  addRequestedId: (field: 'requestedLinkedConversationIds' | 'requestedWebSourceConversationIds' | 'requestedMembershipDocumentIds', id: string) => void;
}

export function useConversationTurnLifecycle({ queryClient, invalidateLists, addRequestedId, lifecycle }: TurnLifecycleDependencies) {
  const api = useApi();
  const pendingCancellationRequestsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    const pending = pendingCancellationRequestsRef.current;
    return () => {
      pending.clear();
    };
  }, []);

  const isUserInitiatedCancellation = useCallback(
    (requestId: string, errorCode?: string): boolean =>
      pendingCancellationRequestsRef.current.has(requestId) && errorCode === ErrorCode.CANCELLED,
    [],
  );
  const runGeneration = useCallback(async (options: {
    conversationId: string;
    content: string;
    showUserBubble: boolean;
    invoke: (_requestId: string) => Promise<ApiResult<ChatResponse>>;
    onFailure?: (_error: string, _refreshed?: ConversationMessage[]) => void;
    retryContext?: OptimisticMessage['retryContext'];
    replacesFailedTempId?: string;
    ownsComposerWhenActiveNull?: boolean;
  }): Promise<GenerationOutcome> => {
    const {
      conversationId: requestConversationId, content, showUserBubble, invoke, onFailure,
      retryContext, replacesFailedTempId, ownsComposerWhenActiveNull = false,
    } = options;
    const state = conversationUiStore.getState();
    const startedAsScoped = isScopedConversation(requestConversationId);
    const ownsComposer = () => {
      const activeId = conversationUiStore.getState().activeConversationId;
      return activeId === requestConversationId || (activeId === null && ownsComposerWhenActiveNull);
    };
    if (state.inFlightGenerations.has(requestConversationId)) {
      if (retryContext?.attachmentImages?.length) {
        useStagedPicturesStore.getState().add(requestConversationId, retryContext.attachmentImages);
      }
      setUiError('A response is already being generated for this conversation.', requestConversationId, { scopedAtStart: startedAsScoped });
      return 'busy';
    }

    let preparedMessages = state.optimisticMessages;
    if (showUserBubble) {
      try {
        preparedMessages = prepareOptimisticMessages(
          state.optimisticMessages, requestConversationId, content, replacesFailedTempId
        );
      } catch (error) {
        setUiError(error, requestConversationId, { scopedAtStart: startedAsScoped });
        // The submitter clears its input while awaiting us; return this unsent text and pictures.
        if (retryContext?.attachmentImages?.length) {
          useStagedPicturesStore.getState().add(requestConversationId, retryContext.attachmentImages);
        }
        if (ownsComposer()) {
          conversationUiStore.setState({ composerDraft: content });
        } else {
          setDraft(conversationDraftKey(requestConversationId), content);
        }
        return 'failed';
      }
    }
    const requestId = crypto.randomUUID();
    let lifecycleCancelled = false;
    let lifecycleDeleted = false;
    const ownsTurn = () => !lifecycleCancelled
      && conversationUiStore.getState().inFlightGenerations.get(requestConversationId) === requestId;
    const userTempId = crypto.randomUUID();
    const assistantTempId = crypto.randomUUID();
    const now = new Date().toISOString();
    const userMessage: OptimisticMessage = {
      tempId: userTempId,
      requestId,
      conversationId: requestConversationId,
      content,
      role: 'user',
      status: 'pending',
      createdAt: now,
      ...(retryContext ? { retryContext } : {}),
      // The bubble shows its pictures before the saved message arrives.
      ...(retryContext?.attachmentImages ? { images: retryContext.attachmentImages } : {}),
    };
    const assistantMessage: OptimisticMessage = {
      tempId: assistantTempId,
      conversationId: requestConversationId,
      content: '',
      role: 'assistant',
      status: 'pending',
      createdAt: now,
    };
    beginOptimisticTurn({
      preparedMessages,
      requestConversationId,
      requestId,
      showUserBubble,
      userTempId,
      userMessage,
      assistantTempId,
      assistantMessage,
      scoped: startedAsScoped,
    });

    const settleOptimisticMessages = (error?: string, refreshed?: ConversationMessage[]) => {
      if (!ownsTurn()) return;
      conversationUiStore.setState(current => {
        const optimisticMessages = new Map(current.optimisticMessages);
        if (error && showUserBubble) {
          const failed = optimisticMessages.get(userTempId);
          if (failed) {
            optimisticMessages.set(userTempId, { ...failed, status: 'failed', error });
          }
        } else {
          optimisticMessages.delete(userTempId);
        }
        optimisticMessages.delete(assistantTempId);
        if (!error) {
          return { optimisticMessages };
        }
        if (isScopedConversation(requestConversationId)) {
          const scopedErrors = new Map(current.scopedErrors);
          scopedErrors.set(requestConversationId, error);
          return { optimisticMessages, scopedErrors };
        }
        if (startedAsScoped) {
          return { optimisticMessages };
        }
        return { optimisticMessages, error };
      });
      if (error) onFailure?.(error, refreshed);
    };

    let unlisten: (() => void) | undefined;
    let pendingStreamParts: ReplyPiece[] = [];
    let pendingSteps: TurnStep[] = [];
    let pendingRetrieval: RetrievalTrace | null = null;
    const flushStreamUpdates = () => {
      const parts = pendingStreamParts;
      const steps = pendingSteps;
      const retrieval = pendingRetrieval;
      pendingStreamParts = [];
      pendingSteps = [];
      pendingRetrieval = null;
      if ((parts.length === 0 && steps.length === 0 && retrieval === null) || lifecycleCancelled) return;
      conversationUiStore.setState(current => {
        const patch: Partial<typeof current> = {};
        if (parts.length > 0) {
          const existing = current.optimisticMessages.get(assistantTempId);
          if (existing) {
            const optimisticMessages = new Map(current.optimisticMessages);
            optimisticMessages.set(assistantTempId, {
              ...existing,
              content: existing.content + parts.map(writtenOf).join(''),
              reply: extendReply(existing.reply ?? [], parts),
            });
            patch.optimisticMessages = optimisticMessages;
          }
        }
        if (steps.length > 0) {
          const liveSteps = new Map(current.liveSteps);
          let nextSteps = liveSteps.get(requestConversationId);
          for (const step of steps) {
            nextSteps = mergeStep(nextSteps, step);
          }
          if (nextSteps) {
            liveSteps.set(requestConversationId, nextSteps);
            patch.liveSteps = liveSteps;
          }
        }
        if (retrieval !== null) {
          const liveRetrieval = new Map(current.liveRetrieval);
          liveRetrieval.set(requestConversationId, retrieval);
          patch.liveRetrieval = liveRetrieval;
        }
        return Object.keys(patch).length > 0 ? patch : current;
      });
    };
    const streamBatcher = createFrameBatcher(flushStreamUpdates, 100, STREAM_COMMIT_INTERVAL_MS);
    // The answer returns before its cited pages are captured and before its
    // grounding check finishes; both arrive on this same channel afterwards.
    // The listener stays up for them after the turn settles, and only for them.
    const streamState: StreamEventState = {
      settled: false,
      awaitingCapture: false,
      awaitingVerification: false,
      readyCapture: null,
      readyVerification: null,
      verificationConversationId: requestConversationId,
    };
    let verificationTimer: ReturnType<typeof setTimeout> | undefined;
    let disposed = false;
    let unregisterLifecycle: (() => void) | undefined;
    const disposeResources = () => {
      disposed = true;
      pendingStreamParts = [];
      pendingSteps = [];
      pendingRetrieval = null;
      streamBatcher.cancel();
      if (verificationTimer) clearTimeout(verificationTimer);
      unlisten?.();
      unlisten = undefined;
    };
    const cancelLifecycle = (reason: ConversationCleanupReason = 'closed') => {
      lifecycleCancelled = true;
      if (reason === 'deleted') lifecycleDeleted = true;
      disposeResources();
    };
    const stopListening = () => {
      disposeResources();
      unregisterLifecycle?.();
      unregisterLifecycle = undefined;
    };
    unregisterLifecycle = lifecycle.register(requestConversationId, cancelLifecycle);
    try {
      unlisten = await subscribeLlmStream(requestId, payload => {
        if (disposed) return;
        applyTurnStreamPayload({
          payload,
          requestId,
          requestConversationId,
          assistantTempId,
          streamState,
          ownsTurn,
          queryClient,
          enqueuePart: part => {
            pendingStreamParts.push(part);
            streamBatcher.schedule();
          },
          enqueueStep: step => {
            pendingSteps.push(step);
            streamBatcher.schedule();
          },
          enqueueRetrieval: retrieval => {
            pendingRetrieval = retrieval;
            streamBatcher.schedule();
          },
          resetParts: () => {
            pendingStreamParts = [];
          },
          stopListening,
        });
      });

      if (disposed || !ownsTurn()) return 'cancelled';
      const result = await invoke(requestId);
      if (!ownsTurn()) return 'cancelled';
      // Do not let a fast terminal response drop the final few queued tokens.
      streamBatcher.flush();
      if (!result.ok) {
        if (isUserInitiatedCancellation(requestId, result.details?.code)) {
          await reconcileCancelledTurn({
            requestConversationId,
            content,
            showUserBubble,
            attachmentImages: retryContext?.attachmentImages,
            api,
            queryClient,
            ownsTurn,
            ownsComposer,
            settleOptimisticMessages,
            scoped: startedAsScoped,
          });
          return 'cancelled';
        }
        const detail: unknown = result.details?.details;
        const errorMessage = typeof detail === 'string' && detail.trim() ? detail : result.error;
        await reconcileFailedTurn({
          requestConversationId,
          errorMessage,
          api,
          queryClient,
          ownsTurn,
          settleOptimisticMessages,
        });
        return 'failed';
      }

      const adopted = await adoptTurnResponse({
        data: result.data,
        requestConversationId,
        userTempId,
        assistantTempId,
        streamState,
        lifecycle,
        cancelLifecycle,
        replaceLifecycleRegistration: nextUnregister => {
          unregisterLifecycle?.();
          unregisterLifecycle = nextUnregister;
        },
        queryClient,
        invalidateLists,
        addRequestedId,
        settleOptimisticMessages,
      });
      if (!adopted) return 'failed';
      return ownsTurn() ? 'answered' : 'cancelled';
    } catch (error) {
      streamBatcher.flush();
      settleOptimisticMessages(getErrorMessage(error));
      return 'failed';
    } finally {
      streamBatcher.cancel();
      streamBatcher.flush();
      if ((streamState.awaitingVerification || streamState.awaitingCapture) && unlisten) {
        // A check that never reports must not leave the badge on "Checking…"
        // until the conversation is reopened: mark it interrupted and stop.
        const pendingMessages = conversationKeys.messages(streamState.verificationConversationId);
        verificationTimer = setTimeout(() => {
          queryClient.setQueryData<ConversationMessage[]>(pendingMessages, current =>
            current ? markVerificationInterrupted(current) : current
          );
          stopListening();
        }, VERIFICATION_WAIT_MS);
      } else {
        stopListening();
      }
      pendingCancellationRequestsRef.current.delete(requestId);
      clearInFlightTurnState({
        requestConversationId,
        requestId,
        lifecycleCancelled,
        discardOptimistic: lifecycleDeleted,
        showUserBubble,
        userTempId,
        assistantTempId,
      });
      if (lifecycleCancelled && !lifecycleDeleted) {
        void queryClient.invalidateQueries({ queryKey: conversationKeys.messages(requestConversationId) });
      }
    }
  }, [addRequestedId, api, invalidateLists, isUserInitiatedCancellation, lifecycle, queryClient]);

  const sendMessage = useCallback(async (
    content: string,
    conversationId?: string | null,
    toolPreferences?: ToolPreferences,
    attachmentNames?: string[],
    attachmentDocumentIds?: string[],
    attachmentImages?: ChatImage[]
  ) => {
    const state = conversationUiStore.getState();
    const usedFallback = conversationId == null && state.activeConversationId == null;
    // The fallback is a Chat conversation: a bound chat is never continued
    // away from what it is bound to.
    const requestConversationId = conversationId
      ?? state.activeConversationId
      ?? getCachedConversations(queryClient).find(conversation => !isBoundChat(conversation))?.id
      ?? null;
    if (!requestConversationId) {
      setUiError('No active conversation selected. Create or select a conversation first.');
      return;
    }
    toolPreferences = withSurfaceFocus(
      findCachedConversation(queryClient, requestConversationId),
      toolPreferences
    );
    return runGeneration({
      conversationId: requestConversationId,
      content,
      showUserBubble: true,
      ownsComposerWhenActiveNull: usedFallback,
      invoke: requestId => api.chatWithConversation(
        requestConversationId,
        content,
        toolPreferences,
        requestId,
        attachmentNames,
        attachmentDocumentIds,
        attachmentImages?.map(image => image.id)
      ),
      retryContext: {
        ...(toolPreferences ? { toolPreferences } : {}),
        ...(attachmentNames ? { attachmentNames } : {}),
        ...(attachmentDocumentIds ? { attachmentDocumentIds } : {}),
        ...(attachmentImages ? { attachmentImages } : {}),
      },
    });
  }, [api, queryClient, runGeneration]);

  const retryFailedMessage = useCallback(async (tempId: string) => {
    const failed = conversationUiStore.getState().optimisticMessages.get(tempId);
    if (failed?.role !== 'user' || failed.status !== 'failed') return;
    await runGeneration({
      conversationId: failed.conversationId,
      content: failed.content,
      showUserBubble: true,
      retryContext: failed.retryContext,
      replacesFailedTempId: tempId,
      invoke: requestId => api.chatWithConversation(
        failed.conversationId,
        failed.content,
        failed.retryContext?.toolPreferences,
        requestId,
        failed.retryContext?.attachmentNames,
        failed.retryContext?.attachmentDocumentIds,
        failed.retryContext?.attachmentImages?.map(image => image.id)
      ),
    });
  }, [api, runGeneration]);

  /**
   * Re-run the last user message.
   *
   * The backend lifts the question off the thread and re-persists it, so no
   * user bubble is pushed here. If generation fails it hands the question back
   * through `onFailure` so the caller can put it in the composer — a
   * regenerate must never cost the user their question.
   *
   * Returns how the turn ended, so callers announce neither an answer that
   * never arrived nor a failure that never happened.
   */
  const regenerateResponse = useCallback(async (
    conversationId: string,
    { toolPreferences, model }: RegenerateOptions = {}
  ): Promise<GenerationOutcome> => {
    const messages = queryClient.getQueryData<ConversationMessage[]>(
      conversationKeys.messages(conversationId)
    ) ?? [];
    const lastUser = findLastMessageByRole(messages, 'user');
    return runGeneration({
      conversationId,
      content: lastUser?.content ?? '',
      showUserBubble: false,
      invoke: requestId => api.regenerateResponse(
        conversationId,
        withSurfaceFocus(findCachedConversation(queryClient, conversationId), toolPreferences),
        requestId,
        model
      ),
      onFailure: (_error, refreshed) => {
        const lastRefreshed = refreshed?.[refreshed.length - 1];
        const restoredInThread =
          lastRefreshed?.role === 'user' && lastRefreshed.status === 'failed';
        if (!restoredInThread && lastUser?.content) {
          if (conversationUiStore.getState().activeConversationId === conversationId) {
            conversationUiStore.setState({ composerDraft: lastUser.content });
          } else {
            const draftKey = conversationDraftKey(conversationId);
            if (!readDraft(draftKey)) {
              setDraft(draftKey, lastUser.content);
            }
          }
        }
      },
    });
  }, [api, queryClient, runGeneration]);

  /** Cancel the active generation for a conversation, if one is in flight. */
  const cancelGeneration = useCallback(async (conversationId?: string | null) => {
    const state = conversationUiStore.getState();
    const id = conversationId ?? state.activeConversationId;
    if (!id) return;
    const requestId = state.inFlightGenerations.get(id);
    if (!requestId) return;
    const startedAsScoped = isScopedConversation(id);
    pendingCancellationRequestsRef.current.add(requestId);
    const result = await api.cancelConversationGeneration(id, requestId);
    if (!result.ok) {
      pendingCancellationRequestsRef.current.delete(requestId);
      setUiError(result.error, id, { scopedAtStart: startedAsScoped });
    }
  }, [api]);

  return { sendMessage, retryFailedMessage, regenerateResponse, cancelGeneration };
}
