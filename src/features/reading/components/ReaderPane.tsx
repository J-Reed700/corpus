import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';

import { Pin, PinOff } from 'lucide-react';

import { useSplitDrag } from '@/components/ui/layout/useSplitDrag';
import { FilePreviewModal } from '@/features/reading/components/FilePreviewModal';
import { SourceReaderBody } from '@/features/reading/components/SourceReaderBody';
import { useCitationDisplayStore } from '@/features/reading/stores/citationDisplayStore';
import {
  READER_DEFAULT_WIDTH,
  READER_MAX_WIDTH,
  READER_MIN_CHAT_WIDTH,
  READER_MIN_WIDTH,
  useReaderStore,
} from '@/features/reading/stores/readerStore';
import { focusReturnTarget } from '@/lib/dom/focusReturn';
import { locatorFromSource, rememberLocation } from '@/shared/sources/passageLocator';


/**
 * The source reader as the third pane beside a thread of text.
 *
 * Mounted once, beside the thread rather than on top of it, because reading a
 * source and reading the answer that cites it is one act: the claim has to
 * stay on screen while its evidence is checked.
 *
 * Below a certain width there is no beside — a 380px reader next to a chat
 * column narrower than 560px gives two unreadable columns instead of one
 * readable one — so under that the reader falls back to the overlay it used to
 * be. The decision comes from the row this pane lives in, not the window: a
 * collapsed sidebar is space the reader can have.
 */

/** How far a keypress moves the drag handle. */
const KEY_STEP = 16;
/** What is left of the chat while the reader is expanded: enough to see it is still there. */
export const READER_FOCUSED_CHAT_WIDTH = 320;

export interface ReaderPaneProps {
  /** Width of the flex row the pane is a child of. */
  rowWidth: number;
  /** That row minus the conversation sidebar: what the chat and the reader share. */
  availableWidth: number;
  /** The text the citations belong to; the reader closes when it changes. */
  resetKey: string | null;
  /** Optional listener notified when the reader's expanded/focused mode toggles. */
  onFocusChange?: (focused: boolean) => void;
}

export function ReaderPane({ rowWidth, availableWidth, resetKey, onFocusChange }: ReaderPaneProps) {
  const session = useReaderStore((state) => state.session);
  const storedWidth = useReaderStore((state) => state.width);
  const setStoredWidth = useReaderStore((state) => state.setWidth);
  const setIndex = useReaderStore((state) => state.setIndex);
  const close = useReaderStore((state) => state.close);
  const rememberResolvedLocation = useReaderStore((state) => state.rememberResolvedLocation);
  const registerPane = useReaderStore((state) => state.registerPane);
  const showCitations = useCitationDisplayStore((state) => state.visible);

  const [isFocused, setIsFocused] = useState(false);
  const [isPinned, setIsPinned] = useState(false);
  const isPinnedRef = useRef(isPinned);
  const prevResetKeyRef = useRef(resetKey);
  const paneRef = useRef<HTMLElement | null>(null);
  const returnFocusRef = useRef<HTMLElement | null>(null);

  const source = session ? session.citations[session.index] ?? null : null;
  const isOpen = Boolean(source);

  useEffect(() => {
    isPinnedRef.current = isPinned;
  }, [isPinned]);

  // A reader left open across a switch closes by default unless the user
  // explicitly pinned it to keep a reference document beside multiple threads.
  useEffect(() => {
    if (prevResetKeyRef.current === resetKey) return;
    prevResetKeyRef.current = resetKey;
    if (!isPinnedRef.current) {
      close();
    }
  }, [resetKey, close]);

  // Leaving the surface closes it too: the pane is the only thing that draws it, and
  // a session that outlives its pane comes back unannounced.
  useEffect(() => close, [close]);
  useEffect(() => registerPane(), [registerPane]);

  // The reader owns its response to reading mode; the shared toggle must not
  // know about one surface's state. This also handles changes from another surface.
  useEffect(() => {
    if (!showCitations && session?.citing) close();
  }, [showCitations, session, close]);

  useEffect(() => {
    if (!isOpen) {
      setIsFocused(false);
      setIsPinned(false);
    }
  }, [isOpen]);

  useEffect(() => {
    onFocusChange?.(isFocused);
    return () => onFocusChange?.(false);
  }, [isFocused, onFocusChange]);

  // Remember what had focus when the reader opened, and take focus, so the
  // reader is reachable from the keyboard and Esc has somewhere to send it back.
  useEffect(() => {
    if (isOpen) {
      returnFocusRef.current = focusReturnTarget();
      paneRef.current?.focus({ preventScroll: true });
      return;
    }
    const target = returnFocusRef.current;
    returnFocusRef.current = null;
    if (target?.isConnected) target.focus({ preventScroll: true });
  }, [isOpen]);

  const maxWidth = useMemo(
    () =>
      Math.max(
        READER_MIN_WIDTH,
        Math.min(READER_MAX_WIDTH, rowWidth * 0.6, availableWidth - READER_MIN_CHAT_WIDTH)
      ),
    [rowWidth, availableWidth]
  );
  const dockedWidth = Math.min(storedWidth, maxWidth);
  const focusedWidth = Math.max(dockedWidth, availableWidth - READER_FOCUSED_CHAT_WIDTH);
  const paneWidth = isFocused ? focusedWidth : dockedWidth;
  // Keep aria-valuemax >= aria-valuenow even when focus mode expands past maxWidth.
  const ariaMaxWidth = isFocused ? Math.max(maxWidth, focusedWidth) : maxWidth;
  const canDock = availableWidth >= READER_MIN_CHAT_WIDTH + READER_MIN_WIDTH;

  const applyWidth = useCallback(
    (px: number) => {
      // Manual drag/keyboard resize exits focused mode so the pane tracks the user's width.
      setIsFocused(false);
      setStoredWidth(Math.min(maxWidth, Math.max(READER_MIN_WIDTH, px)));
    },
    [maxWidth, setStoredWidth]
  );

  const { dragging: isDragging, pointerProps } = useSplitDrag({
    width: paneWidth,
    min: READER_MIN_WIDTH,
    max: ariaMaxWidth,
    side: -1,
    onMove: applyWidth,
  });

  const handleLocationResolved = useCallback(
    (chunkId: string, label: string) => {
      // Remembered globally, so every citation row for this chunk shows the
      // page, and in the store, so the answers on screen re-render with it now.
      rememberLocation(chunkId, label);
      rememberResolvedLocation(chunkId, label);
    },
    [rememberResolvedLocation]
  );

  // Esc closes from anywhere on the surface, except where it is someone's
  // character: a composer or a field owns its own Escape.
  useEffect(() => {
    if (!isOpen || !canDock) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      const target = event.target;
      if (
        target instanceof Element &&
        target.closest('input, textarea, select, [contenteditable="true"]')
      ) {
        return;
      }
      event.preventDefault();
      close();
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [isOpen, canDock, close]);

  const handleHandleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      applyWidth(paneWidth + KEY_STEP);
      return;
    }
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      applyWidth(paneWidth - KEY_STEP);
    }
  };

  const locator = useMemo(
    () => (source ? locatorFromSource(source, session?.excerptChunkId ?? source.chunkId, session?.occurrence ?? null) : null),
    [source, session?.excerptChunkId, session?.occurrence]
  );

  if (!session || !source || (session.citing && !showCitations)) return null;

  if (!canDock) {
    return (
      <FilePreviewModal
        presentation="reading-pane"
        isOpen
        onClose={close}
        source={source}
        initialLocator={locator}
        citations={session.citations}
        citationIndex={session.index}
        onCitationIndexChange={setIndex}
        onLocationResolved={handleLocationResolved}
        ownerKey={session.ownerKey}
        conversationId={session.conversationId ?? null}
        occurrence={session.occurrence}
      />
    );
  }

  return (
    <aside
      ref={paneRef}
      tabIndex={-1}
      aria-label="Source reader"
      className={`reader-pane${isDragging ? ' reader-pane--dragging' : ''}`}
      style={{ width: `${paneWidth}px` }}
    >
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize source reader"
        aria-valuenow={Math.round(Math.min(ariaMaxWidth, Math.max(READER_MIN_WIDTH, paneWidth)))}
        aria-valuemin={READER_MIN_WIDTH}
        aria-valuemax={Math.round(ariaMaxWidth)}
        tabIndex={0}
        className="reader-pane-handle"
        {...pointerProps}
        onDoubleClick={() => applyWidth(READER_DEFAULT_WIDTH)}
        onKeyDown={handleHandleKeyDown}
      />
      <div className="flex shrink-0 items-center justify-between border-b border-border-subtle bg-surface-sunken/50 px-3 py-1">
        <span className="text-xxs font-medium text-text-muted">
          {isPinned ? 'Pinned across conversations' : 'Reference reader'}
        </span>
        <button
          type="button"
          aria-label={isPinned ? 'Unpin reader' : 'Pin reader'}
          aria-pressed={isPinned}
          title={isPinned ? 'Unpin reader so switching conversations closes it' : 'Pin reader across conversation switches'}
          onClick={() => setIsPinned((pinned) => !pinned)}
          className={`inline-flex h-6 items-center gap-1 rounded-md px-2 text-xxs font-medium transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring ${
            isPinned
              ? 'bg-accent-muted text-accent'
              : 'text-text-secondary hover:bg-surface-raised hover:text-text-primary'
          }`}
        >
          {isPinned ? (
            <>
              <PinOff className="h-3 w-3" strokeWidth={1.75} aria-hidden="true" />
              Pinned
            </>
          ) : (
            <>
              <Pin className="h-3 w-3" strokeWidth={1.75} aria-hidden="true" />
              Pin
            </>
          )}
        </button>
      </div>
      <SourceReaderBody
        presentation="docked"
        source={source}
        onClose={close}
        initialLocator={locator}
        citations={session.citations}
        citationIndex={session.index}
        onCitationIndexChange={setIndex}
        onLocationResolved={handleLocationResolved}
        ownerKey={session.ownerKey}
        conversationId={session.conversationId ?? null}
        occurrence={session.occurrence}
        isFocused={isFocused}
        onToggleFocus={() => setIsFocused((value) => !value)}
      />
    </aside>
  );
}
