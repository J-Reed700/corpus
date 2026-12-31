import { useCallback, useEffect, useRef, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';
import { useLocation, useSearchParams } from 'react-router';

import { useApi } from '@/contexts/ApiContext';
import { fetchDocumentFileName, useLinkDocumentToSpaceMutation } from '@/features/chat/hooks/useDocumentLinkRequest';
import { readTangentParent, showConversation } from '@/features/chat/hooks/useOpenConversation';
import { conversationUiStore } from '@/features/chat/stores/conversationUiStore';
import { GENERAL_SPACE_ID } from '@/features/spaces';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { isBoundChat } from '@/shared/conversations/boundChats';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import { conversationDraftKey, setDraft } from '@/shared/drafts/drafts';
import { toast } from '@/stores/toastStore';
import type { Conversation } from '@/types/domain/conversation';
import { scrollToMessage } from '@/utils/chat/chatMessageNavigation';

export function formatQuotedDraft(quote: string): string {
  const quoted = quote
    .split('\n')
    .map((line) => `> ${line}`)
    .join('\n');
  return `${quoted}\n\n`;
}

function extractLocationDraft(state: unknown): {
  hasDraftIntent: boolean;
  formattedDraft: string | null;
} {
  const requestedQuote =
    state && typeof state === 'object' && 'quote' in state && typeof state.quote === 'string' && state.quote
      ? state.quote
      : null;
  const requestedDraft =
    state && typeof state === 'object' && 'draft' in state && typeof state.draft === 'string' && state.draft
      ? state.draft
      : null;
  const hasDraftIntent = Boolean(requestedQuote || requestedDraft);
  const formattedDraft = requestedQuote?.trim()
    ? formatQuotedDraft(requestedQuote)
    : requestedDraft?.trim()
      ? requestedDraft.trim()
      : null;
  return { hasDraftIntent, formattedDraft };
}

interface PendingConversationRequest {
  requestId: number;
  awaitingCreate: boolean;
  skipConversationId: string | null;
  targetConversationId: string | null;
}

function isRequestReady(request: PendingConversationRequest, activeConversationId: string | null): boolean {
  if (request.awaitingCreate || !activeConversationId) return false;
  if (request.targetConversationId !== null) {
    return activeConversationId === request.targetConversationId;
  }
  if (request.skipConversationId !== null && request.skipConversationId === activeConversationId) {
    return false;
  }
  return true;
}

export interface NewConversationOutcome {
  ok: boolean;
  conversationId?: string;
}

export interface UseChatDeepLinksOptions {
  handleNewConversation: () => Promise<NewConversationOutcome>;
}

/**
 * Single atomic owner of `/chat` URL query parameters (`spaceId`, `new`,
 * `documentId`, `conversationId`, `messageId`), router state (`quote`, `draft`),
 * and bound-chat redirection.
 *
 * URL parameters are parsed and consumed in one pass so sibling requests
 * (for example `?spaceId=...&new=1&documentId=...`) never race over
 * `setSearchParams`, and quoted drafts are written directly into `useDraftStore`
 * keyed by conversation id without a secondary `composerDraft` handoff.
 */
export function useChatDeepLinks({ handleNewConversation }: UseChatDeepLinksOptions): void {
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useAppNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const location = useLocation();

  const loadConversations = useConversationsStore((state) => state.loadConversations);
  const setSelectedSpace = useConversationsStore((state) => state.setSelectedSpace);
  const selectConversation = useConversationsStore((state) => state.selectConversation);
  const activeConversationId = useConversationsStore((state) => state.activeConversationId);
  const conversations = useConversationsStore((state) => state.conversations);
  const loadConversationLinkedDocuments = useConversationsStore(
    (state) => state.loadConversationLinkedDocuments,
  );
  const { mutateAsync: linkDocumentToSpace } = useLinkDocumentToSpaceMutation();

  /**
   * The bound chat a link here was sent on to. It is sent once, and the link
   * then stays as it is: tidying the address would navigate back to Chat.
   */
  const sentOnRef = useRef<string | null>(null);
  const mountedRef = useRef(true);
  const selectingConversationRef = useRef<string | null>(null);
  const pendingRequestIdRef = useRef(0);

  /** A `?documentId=` request waiting for the conversation it belongs to. */
  const [pendingDocumentLink, setPendingDocumentLink] = useState<(PendingConversationRequest & {
    documentId: string;
  }) | null>(null);
  /** A `location.state.quote`/`draft` waiting for a conversation id to write its draft to. */
  const [pendingQuote, setPendingQuote] = useState<(PendingConversationRequest & {
    draft: string;
  }) | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const sendOn = useCallback(
    (conversation: Conversation) => {
      // A chat that finished loading after the reader left must not pull them away.
      if (!mountedRef.current || sentOnRef.current === conversation.id) return;
      sentOnRef.current = conversation.id;
      const show = (parent: Conversation | null) => showConversation(conversation, parent, navigate, { replace: true });
      const parentId = conversation.tangentParentId;
      const known = parentId && queryClient.getQueryData<Conversation>(conversationKeys.detail(parentId));
      if (!parentId || known) {
        show(known || null);
        return;
      }
      void readTangentParent(api, conversation).then((parent) => {
        if (!mountedRef.current) return;
        if (parent !== undefined) {
          show(parent);
          return;
        }
        // That it failed has been said. The link leaves the address, so it is
        // not tried again when another chat is picked, but is when followed again.
        sentOnRef.current = null;
        setSearchParams(
          (prev) => {
            if (prev.get('conversationId') !== conversation.id) return prev;
            const next = new URLSearchParams(prev);
            next.delete('conversationId');
            next.delete('messageId');
            return next;
          },
          { replace: true },
        );
      });
    },
    [api, navigate, queryClient, setSearchParams],
  );

  // Chat never shows a bound chat: an Explorer thread would be continued
  // without its folder, and a tutor chat lives in its course. A link to one is
  // sent on to where it lives; coming back lands on the newest Chat
  // conversation instead, or on none.
  const activeConversation =
    conversations.find((conversation) => conversation.id === activeConversationId) ??
    (activeConversationId
      ? queryClient.getQueryData<Conversation>(conversationKeys.detail(activeConversationId))
      : undefined);
  const activeIsBound = Boolean(activeConversation && isBoundChat(activeConversation));
  const linkedConversationId = searchParams.get('conversationId');

  useEffect(() => {
    if (!activeConversation || !activeIsBound) return;
    if (linkedConversationId === activeConversation.id) sendOn(activeConversation);
    const next = conversations.find((conversation) => !isBoundChat(conversation));
    if (next) void selectConversation(next.id);
    else conversationUiStore.setState({ activeConversationId: null });
  }, [activeConversation, activeIsBound, conversations, linkedConversationId, selectConversation, sendOn]);

  // Atomic URL query-param and router-state intake: parses `spaceId`, `new`,
  // `documentId`, `quote`/`draft`, and `conversationId` in one pass and writes
  // the cleaned search params at most once.
  useEffect(() => {
    const requestedSpaceId = searchParams.get('spaceId');
    const startedNewConversation = searchParams.get('new') === '1';
    const requestedDocumentId = searchParams.get('documentId');
    const requestedConversationId = searchParams.get('conversationId');
    const requestedMessageId = searchParams.get('messageId');
    const { hasDraftIntent, formattedDraft } = extractLocationDraft(location.state);

    const nextParams = new URLSearchParams(searchParams);
    let paramsChanged = false;
    let clearLocationState = false;
    let redirectedAway = false;

    if (requestedSpaceId) {
      nextParams.delete('spaceId');
      paramsChanged = true;
      const targetSpaceId = requestedSpaceId === 'all' ? null : requestedSpaceId;
      setSelectedSpace(targetSpaceId);
      void loadConversations({ spaceId: targetSpaceId });
    }

    if (startedNewConversation || requestedDocumentId || hasDraftIntent) {
      if (startedNewConversation) {
        nextParams.delete('new');
        paramsChanged = true;
      }
      if (requestedDocumentId) {
        nextParams.delete('documentId');
        paramsChanged = true;
      }
      if (hasDraftIntent) {
        clearLocationState = true;
      }

      const requestId = ++pendingRequestIdRef.current;

      if (!startedNewConversation) {
        if (formattedDraft) {
          const targetConversationId = requestedConversationId ?? activeConversationId;
          if (targetConversationId) {
            setDraft(conversationDraftKey(targetConversationId), formattedDraft);
          } else {
            setPendingQuote({
              draft: formattedDraft,
              requestId,
              awaitingCreate: false,
              skipConversationId: null,
              targetConversationId: null,
            });
          }
        }
        if (requestedDocumentId) {
          setPendingDocumentLink({
            documentId: requestedDocumentId,
            requestId,
            awaitingCreate: false,
            skipConversationId: null,
            targetConversationId: requestedConversationId ?? null,
          });
        }
      } else {
        const skipConversationId = activeConversationId ?? null;
        if (formattedDraft) {
          setPendingQuote({
            draft: formattedDraft,
            requestId,
            awaitingCreate: true,
            skipConversationId,
            targetConversationId: null,
          });
        }
        if (requestedDocumentId) {
          setPendingDocumentLink({
            documentId: requestedDocumentId,
            requestId,
            awaitingCreate: true,
            skipConversationId,
            targetConversationId: null,
          });
        }

        void handleNewConversation().then((outcome) => {
          if (!outcome.ok) {
            setPendingQuote((current) => (current?.requestId === requestId ? null : current));
            setPendingDocumentLink((current) => (current?.requestId === requestId ? null : current));
            return;
          }
          const targetConversationId = outcome.conversationId ?? null;
          if (formattedDraft && targetConversationId) {
            setDraft(conversationDraftKey(targetConversationId), formattedDraft);
            setPendingQuote((current) => (current?.requestId === requestId ? null : current));
          } else {
            setPendingQuote((current) =>
              current?.requestId === requestId
                ? { ...current, awaitingCreate: false, targetConversationId }
                : current,
            );
          }
          setPendingDocumentLink((current) =>
            current?.requestId === requestId
              ? { ...current, awaitingCreate: false, targetConversationId }
              : current,
          );
        });
      }
    }

    if (requestedConversationId) {
      const knownRequested =
        conversations.find((conversation) => conversation.id === requestedConversationId) ??
        queryClient.getQueryData<Conversation>(conversationKeys.detail(requestedConversationId));
      if (knownRequested && isBoundChat(knownRequested)) {
        sendOn(knownRequested);
        redirectedAway = true;
      } else if (activeConversationId !== requestedConversationId) {
        if (selectingConversationRef.current !== requestedConversationId) {
          selectingConversationRef.current = requestedConversationId;
          void selectConversation(requestedConversationId).finally(() => {
            const detail = queryClient.getQueryData<Conversation>(conversationKeys.detail(requestedConversationId));
            if (detail && isBoundChat(detail)) {
              sendOn(detail);
            } else if (detail?.tangentParentId) {
              const parentId = detail.tangentParentId;
              setSearchParams(
                (prev) => {
                  if (prev.get('conversationId') !== requestedConversationId) return prev;
                  const updated = new URLSearchParams(prev);
                  updated.set('conversationId', parentId);
                  return updated;
                },
                { replace: true },
              );
            }
            if (selectingConversationRef.current === requestedConversationId) {
              selectingConversationRef.current = null;
            }
          });
        }
      } else if (!requestedMessageId && sentOnRef.current !== requestedConversationId) {
        nextParams.delete('conversationId');
        paramsChanged = true;
      }
    }

    if (!redirectedAway && (paramsChanged || clearLocationState)) {
      setSearchParams(
        nextParams,
        clearLocationState ? { replace: true, state: null } : { replace: true },
      );
    }
  }, [
    activeConversationId,
    conversations,
    handleNewConversation,
    loadConversations,
    location.state,
    queryClient,
    searchParams,
    selectConversation,
    sendOn,
    setSearchParams,
    setSelectedSpace,
  ]);

  // Fulfill parked quote drafts and document links once the target conversation is active.
  useEffect(() => {
    if (pendingQuote && activeConversationId && isRequestReady(pendingQuote, activeConversationId)) {
      const { draft } = pendingQuote;
      setPendingQuote(null);
      setDraft(conversationDraftKey(activeConversationId), draft);
    }

    if (!pendingDocumentLink || !activeConversationId || !isRequestReady(pendingDocumentLink, activeConversationId)) {
      return;
    }

    const { documentId } = pendingDocumentLink;
    // Cleared first: this effect re-runs on `conversations`, and the work
    // must happen exactly once.
    setPendingDocumentLink(null);

    void (async () => {
      const conversationId = activeConversationId;
      const conversation =
        conversations.find((item) => item.id === conversationId) ??
        queryClient.getQueryData<Conversation>(conversationKeys.detail(conversationId));
      const spaceId = conversation?.spaceId ?? GENERAL_SPACE_ID;

      // Space membership is the one scoping lever the backend enforces, so
      // that is what we set. No space is created here: silently narrowing
      // every future answer in a thread is not something a URL should do.
      const linked = await linkDocumentToSpace({ documentId, spaceId });
      if (!linked.ok) {
        toast.error("Couldn't attach that document", { message: linked.error });
        return;
      }
      await loadConversationLinkedDocuments(conversationId);

      const fileName = await fetchDocumentFileName(documentId, api);
      if (!fileName) return;
      // Only claim scoping when retrieval really is scoped.
      toast.success(
        spaceId === GENERAL_SPACE_ID ? `Asking about ${fileName}.` : `Scoped to ${fileName}.`,
      );
    })();
  }, [
    activeConversationId,
    api,
    conversations,
    linkDocumentToSpace,
    loadConversationLinkedDocuments,
    pendingDocumentLink,
    pendingQuote,
    queryClient,
  ]);

  // Scroll to a deep-linked message once its conversation is active, consuming
  // both parameters when scrolling settles.
  const requestedMessageId = searchParams.get('messageId');
  useEffect(() => {
    if (!linkedConversationId || !requestedMessageId || sentOnRef.current === linkedConversationId) return;
    if (activeConversationId !== linkedConversationId) return;

    // The deep link is consumed either way: left in the URL, a back-navigation
    // or a re-render would jump the reader away from wherever they have since
    // scrolled to.
    return scrollToMessage(requestedMessageId, {
      onSettled: () => {
        setSearchParams(
          (prev) => {
            if (
              prev.get('conversationId') !== linkedConversationId ||
              prev.get('messageId') !== requestedMessageId
            ) {
              return prev;
            }
            const nextParams = new URLSearchParams(prev);
            nextParams.delete('conversationId');
            nextParams.delete('messageId');
            return nextParams;
          },
          { replace: true },
        );
      },
    });
  }, [activeConversationId, linkedConversationId, requestedMessageId, setSearchParams]);
}
