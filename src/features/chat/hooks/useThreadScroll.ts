import { useCallback, useEffect, useRef, useState } from 'react';

import type { VirtualizedMessageListHandle } from '@/features/chat/components/VirtualizedMessageList';

interface FreshTracker<TMessage> {
  conversationId: string | null;
  knownIds: Set<string>;
  freshKeys: Set<string>;
  messages: TMessage[];
}

/**
 * Following the thread: which message is in view, jumping to one or to the
 * latest, which messages just arrived, and keeping the newest in view while
 * the reader is at the bottom.
 */
export function useThreadScroll<TMessage>({
  activeConversationId,
  messages,
  getMessageKey,
  prefersReducedMotion,
}: {
  activeConversationId: string | null;
  messages: TMessage[];
  getMessageKey: (message: TMessage) => string;
  prefersReducedMotion: boolean | null;
}) {
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const messageListRef = useRef<VirtualizedMessageListHandle>(null);
  const previousConversationIdRef = useRef<string | null>(null);
  const previousMessageCountRef = useRef(0);
  const shouldAutoScrollRef = useRef(true);
  const [visibleMessage, setVisibleMessage] = useState<{ conversationId: string | null; index: number }>({
    conversationId: null,
    index: 0,
  });

  // Track newly arrived message keys via derived React state (no ref mutation
  // inside render/useMemo so the React 19 Compiler stays happy).
  const normalizedConversationId = activeConversationId ?? null;
  const [freshTracker, setFreshTracker] = useState<FreshTracker<TMessage>>(() => ({
    conversationId: normalizedConversationId,
    knownIds: new Set(messages.map(getMessageKey)),
    freshKeys: new Set<string>(),
    messages,
  }));

  if (freshTracker.conversationId !== normalizedConversationId) {
    setFreshTracker({
      conversationId: normalizedConversationId,
      knownIds: new Set(messages.map(getMessageKey)),
      freshKeys: new Set<string>(),
      messages,
    });
  } else if (freshTracker.messages !== messages) {
    const nextKnown = new Set(freshTracker.knownIds);
    const nextFresh = new Set<string>();
    for (const message of messages) {
      const key = getMessageKey(message);
      if (!nextKnown.has(key)) {
        nextFresh.add(key);
        nextKnown.add(key);
      }
    }
    if (nextFresh.size > 0 || freshTracker.freshKeys.size > 0) {
      setFreshTracker({
        conversationId: normalizedConversationId,
        knownIds: nextKnown,
        freshKeys: nextFresh,
        messages,
      });
    }
  }

  const handleVisibleMessage = useCallback((index: number) => {
    setVisibleMessage((prev) =>
      prev.conversationId === activeConversationId && prev.index === index
        ? prev
        : { conversationId: activeConversationId, index },
    );
  }, [activeConversationId]);

  const navigateToMessage = useCallback((index: number) => {
    // Jump to the beginning even when the answer is several screens tall.
    // Disable following first so a streaming update cannot pull us back down.
    shouldAutoScrollRef.current = false;
    messageListRef.current?.scrollToIndex(index, { align: 'start', behavior: 'auto' });
  }, []);

  const navigateToLatest = useCallback(() => {
    shouldAutoScrollRef.current = true;
    messageListRef.current?.scrollToIndex(messages.length - 1, { align: 'end', behavior: 'auto' });
  }, [messages.length]);

  // While pinned to bottom during active streaming, follow content height growth
  // smoothly via ResizeObserver + direct `scrollTop = scrollHeight` instead of
  // thrashing `virtualizer.scrollToIndex` on every token batch.
  useEffect(() => {
    const container = scrollContainerRef.current;
    if (!container || typeof ResizeObserver === 'undefined') return;
    const listChild = container.firstElementChild;
    if (!listChild) return;

    const observer = new ResizeObserver(() => {
      if (!shouldAutoScrollRef.current) return;
      if (container.scrollHeight > container.clientHeight) {
        container.scrollTop = container.scrollHeight;
      }
    });
    observer.observe(listChild);
    return () => observer.disconnect();
  }, [activeConversationId, messages.length]);

  useEffect(() => {
    const container = scrollContainerRef.current;
    if (!container) return;

    const previousConversationId = previousConversationIdRef.current;
    const previousMessageCount = previousMessageCountRef.current;
    const isConversationChange = previousConversationId !== activeConversationId;
    const isInitialMessageLoad = previousMessageCount === 0;
    const didMessageCountIncrease = messages.length > previousMessageCount;
    previousConversationIdRef.current = activeConversationId ?? null;
    previousMessageCountRef.current = messages.length;

    if (isConversationChange) {
      shouldAutoScrollRef.current = true;
    } else if (!shouldAutoScrollRef.current) {
      return;
    }

    // When streaming content grows on an existing turn inside a laid-out scroll
    // viewport, snap directly via `scrollTop = scrollHeight` instead of invoking
    // `virtualizer.scrollToIndex` on every token batch.
    if (!isConversationChange && !isInitialMessageLoad && !didMessageCountIncrease) {
      if (container.scrollHeight > container.clientHeight) {
        container.scrollTop = container.scrollHeight;
        return;
      }
    }

    // The global `prefers-reduced-motion` rule in index.css covers CSS
    // transitions, not programmatic scrolling: this ride has to be opted out
    // of here or it happens on every message.
    messageListRef.current?.scrollToIndex(messages.length - 1, {
      align: 'end',
      // The conversation can arrive before its messages. Treat that first
      // batch as a jump too; smooth scrolling through estimated long rows
      // can stop partway down the history and compete with a navigation click.
      behavior:
        isConversationChange || isInitialMessageLoad || prefersReducedMotion || !didMessageCountIncrease
          ? 'auto'
          : 'smooth',
    });
  }, [messages, activeConversationId, prefersReducedMotion]);

  return {
    scrollContainerRef,
    messageListRef,
    shouldAutoScrollRef,
    visibleMessage,
    handleVisibleMessage,
    navigateToMessage,
    navigateToLatest,
    freshMessageKeys: freshTracker.freshKeys,
  };
}
