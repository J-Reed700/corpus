import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { ArrowDownToLine, ChevronDown, ChevronUp, List, PanelRightClose, Search, X } from 'lucide-react';

import { useChatNavigationStore } from '@/features/chat/stores/chatNavigationStore';
import type { ConversationMessage, OptimisticMessage } from '@/types/domain/conversation';
import { plainTextOf } from '@/utils/chat/replyPieces';

import '@/features/chat/components/conversation-navigator.css';

type NavigableMessage = ConversationMessage | OptimisticMessage;

interface ConversationNavigatorProps {
  messages: NavigableMessage[];
  activeIndex: number;
  getKey: (message: NavigableMessage) => string;
  onNavigate: (index: number) => void;
  onLatest: () => void;
}

function roleLabel(role: string): string {
  if (role === 'user') return 'You';
  if (role === 'assistant') return 'Assistant';
  return 'System';
}

const IMAGE_MD_RE = /!\[([^\]]*)\]\([^)]*\)/g;
const LINK_MD_RE = /\[([^\]]+)\]\([^)]*\)/g;
const FORMAT_CHARS_RE = /[#*`_>~]/g;
const WHITESPACE_RE = /\s+/g;

function computePreview(message: NavigableMessage): string {
  // Bound the work even for a large answer streaming on every token.
  const text = plainTextOf(message).slice(0, 500)
    .replace(IMAGE_MD_RE, '$1')
    .replace(LINK_MD_RE, '$1')
    .replace(FORMAT_CHARS_RE, '')
    .replace(WHITESPACE_RE, ' ')
    .trim();
  if (!text) return message.status === 'pending' || message.status === 'processing' ? 'Thinking…' : 'Empty message';
  return text.length > 96 ? `${text.slice(0, 96)}…` : text;
}

/**
 * Memoizes checkpoint preview strings by `(messageKey, contentLength, status)`
 * so regex cleanup never re-runs on settled messages during renders or scrolls.
 */
interface PreviewCacheEntry {
  length: number;
  status: string | undefined;
  preview: string;
}

const previewCache = new Map<string, PreviewCacheEntry>();

function memoizedPreview(message: NavigableMessage, key: string): string {
  const length = typeof message.content === 'string' ? message.content.length : 0;
  const cached = previewCache.get(key);
  if (cached?.length === length && cached.status === message.status) {
    return cached.preview;
  }
  const next = computePreview(message);
  // Keep cache bounded across long-lived sessions.
  if (previewCache.size > 4000) {
    const firstKey = previewCache.keys().next().value;
    if (firstKey !== undefined) previewCache.delete(firstKey);
  }
  previewCache.set(key, { length, status: message.status, preview: next });
  return next;
}

const ROW_HEIGHT = 60;
const FILTER_THRESHOLD = 6;

interface FilteredCheckpoint {
  message: NavigableMessage;
  key: string;
  originalIndex: number;
  label: string;
  role: string;
}

/** Small, fixed-height rows keep even a very long outline cheap to open. */
function Checkpoints({
  messages,
  activeIndex,
  getKey,
  onNavigate,
  id,
  filterQuery,
}: Omit<ConversationNavigatorProps, 'onLatest'> & { id: string; filterQuery: string }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const needle = filterQuery.trim().toLowerCase();

  const visibleEntries = useMemo<FilteredCheckpoint[]>(() => {
    if (!needle) {
      // Avoid eagerly pre-scanning 10k messages when no filter is active:
      // only resolve rows the virtualizer renders.
      return [];
    }
    const matched: FilteredCheckpoint[] = [];
    for (let index = 0; index < messages.length; index += 1) {
      const message = messages[index];
      const key = getKey(message);
      const label = memoizedPreview(message, key);
      const role = roleLabel(message.role);
      if (label.toLowerCase().includes(needle) || role.toLowerCase().includes(needle)) {
        matched.push({ message, key, originalIndex: index, label, role });
      }
    }
    return matched;
  }, [getKey, messages, needle]);

  const count = needle ? visibleEntries.length : messages.length;
  const getItemKey = useCallback(
    (index: number) => (needle ? visibleEntries[index].key : getKey(messages[index])),
    [getKey, messages, needle, visibleEntries],
  );
  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => scrollRef.current,
    getItemKey,
    estimateSize: () => ROW_HEIGHT,
    overscan: 3,
  });

  // One scroll, not scrollToIndex: its later checks would take back a scroll the reader makes in the meantime.
  useEffect(() => {
    if (needle) return;
    const list = scrollRef.current;
    if (!list) return;
    const top = activeIndex * ROW_HEIGHT;
    const bottom = top + ROW_HEIGHT;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight;
  }, [activeIndex, needle]);

  return (
    <div id={id} ref={scrollRef} className="conversation-checkpoints" aria-label="Message checkpoints">
      {needle && visibleEntries.length === 0 ? (
        <p className="px-2 py-4 text-center text-xxs text-text-muted">No matching messages.</p>
      ) : (
        <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
          {virtualizer.getVirtualItems().map((row) => {
            const entry = needle
              ? visibleEntries[row.index]
              : (() => {
                  const message = messages[row.index];
                  const key = getKey(message);
                  return {
                    message,
                    key,
                    originalIndex: row.index,
                    label: memoizedPreview(message, key),
                    role: roleLabel(message.role),
                  };
                })();
            const isActive = entry.originalIndex === activeIndex;
            return (
              <button
                key={row.key}
                type="button"
                className="conversation-checkpoint"
                style={{ height: row.size, transform: `translateY(${row.start}px)` }}
                aria-label={`Message ${entry.originalIndex + 1}, ${entry.role}: ${entry.label}`}
                aria-current={isActive ? 'location' : undefined}
                title={entry.label}
                onClick={() => onNavigate(entry.originalIndex)}
              >
                <span className="conversation-checkpoint-number">{entry.originalIndex + 1}</span>
                <span className="min-w-0">
                  <span className="block text-xxs font-medium text-text-muted">{entry.role}</span>
                  <span className="line-clamp-2 text-xxs leading-[15px]">{entry.label}</span>
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

/** Crisp 5-dot progress indicator used in the compact collapsed rail for 100+ turn threads. */
function CompactProgressDots({ current, total }: { current: number; total: number }) {
  const ratio = total > 1 ? current / (total - 1) : 1;
  const activeDot = Math.min(4, Math.max(0, Math.round(ratio * 4)));
  return (
    <span className="conversation-navigator-dots" aria-hidden="true">
      {[0, 1, 2, 3, 4].map((dot) => (
        <span
          key={dot}
          className="conversation-navigator-dot"
          data-active={dot === activeDot ? 'true' : undefined}
        />
      ))}
    </span>
  );
}

export function ConversationNavigator({ messages, activeIndex, getKey, onNavigate, onLatest }: ConversationNavigatorProps) {
  const expanded = useChatNavigationStore((state) => state.expanded);
  const setExpanded = useChatNavigationStore((state) => state.setExpanded);
  const [filterQuery, setFilterQuery] = useState('');
  const toggleRef = useRef<HTMLButtonElement>(null);
  const checkpointsId = useId();
  useEffect(() => {
    if (!expanded) setFilterQuery('');
  }, [expanded]);

  if (messages.length < 2) return null;
  const current = Math.min(Math.max(activeIndex, 0), messages.length - 1);
  const isLongThread = messages.length >= 100;

  return (
    <nav
      className="conversation-navigator"
      data-expanded={expanded || undefined}
      aria-label="Conversation navigation"
      onKeyDown={(event) => {
        if (event.key === 'Escape' && expanded) {
          event.stopPropagation();
          setExpanded(false);
          toggleRef.current?.focus();
        }
      }}
    >
      <div className="conversation-navigator-heading">
        {expanded && <span className="pl-2 text-xxs font-medium">Messages</span>}
        <button
          ref={toggleRef}
          type="button"
          className="conversation-navigator-control"
          aria-label={expanded ? 'Collapse conversation outline' : 'Expand conversation outline'}
          aria-expanded={expanded}
          aria-controls={expanded ? checkpointsId : undefined}
          title={expanded ? 'Collapse conversation outline' : 'Conversation outline'}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? <PanelRightClose size={15} /> : <List size={16} />}
        </button>
      </div>
      <div
        className="conversation-navigator-position"
        title={`Message ${current + 1} of ${messages.length} · ${roleLabel(messages[current].role)}`}
      >
        {expanded ? (
          `Message ${current + 1} of ${messages.length}`
        ) : isLongThread ? (
          <CompactProgressDots current={current} total={messages.length} />
        ) : (
          <span className="conversation-navigator-stack">
            <span>{current + 1}</span>
            <span className="text-text-muted">{messages.length}</span>
          </span>
        )}
      </div>
      {expanded && messages.length >= FILTER_THRESHOLD && (
        <div className="conversation-navigator-filter">
          <Search className="conversation-navigator-filter-icon" size={12} aria-hidden="true" />
          <input
            type="text"
            value={filterQuery}
            onChange={(event) => setFilterQuery(event.target.value)}
            placeholder="Filter messages…"
            aria-label="Filter messages"
            className="conversation-navigator-filter-input"
          />
          {filterQuery && (
            <button
              type="button"
              onClick={() => setFilterQuery('')}
              aria-label="Clear message filter"
              className="conversation-navigator-filter-clear"
            >
              <X size={11} aria-hidden="true" />
            </button>
          )}
        </div>
      )}
      {expanded && (
        <Checkpoints
          id={checkpointsId}
          messages={messages}
          activeIndex={current}
          getKey={getKey}
          onNavigate={onNavigate}
          filterQuery={filterQuery}
        />
      )}
      <div className="conversation-navigator-actions">
        <button type="button" className="conversation-navigator-control" aria-label="Previous message" title="Previous message" disabled={current === 0} onClick={() => onNavigate(current - 1)}>
          <ChevronUp size={15} />
        </button>
        <button type="button" className="conversation-navigator-control" aria-label="Next message" title="Next message" disabled={current === messages.length - 1} onClick={() => onNavigate(current + 1)}>
          <ChevronDown size={15} />
        </button>
        <button type="button" className="conversation-navigator-control" aria-label="Jump to latest message" title="Jump to latest message" onClick={onLatest}>
          <ArrowDownToLine size={14} />
          {expanded && <span className="ml-1 text-xxs">Latest</span>}
        </button>
      </div>
    </nav>
  );
}
