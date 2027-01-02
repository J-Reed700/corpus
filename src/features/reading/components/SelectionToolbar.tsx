import { useLayoutEffect, useRef, useState } from 'react';

import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { Bookmark, MessageSquare, NotebookPen } from 'lucide-react';
import { createPortal } from 'react-dom';

import type { TextSelectionState } from '../hooks/useTextSelection';

/**
 * Capture actions shown over a text selection.
 *
 * Rendered through a portal with `position: fixed` and the raw viewport rect,
 * clamped strictly inside the viewport so it never clips off-screen. Every
 * button cancels `mousedown` — without that the selection collapses before the
 * click handler ever sees it.
 *
 * All three actions are always available, so there is no disabled variant.
 */

export interface SelectionToolbarProps {
  selection: TextSelectionState;
  onReference?: (_text: string) => void | Promise<void>;
  onAddToJournal: (_text: string) => void | Promise<void>;
  onAskAbout?: (_text: string) => void;
}

const VIEWPORT_MARGIN = 12;
const FLIP_THRESHOLD_TOP = 56;
const TOOLBAR_GAP = 8;
const FALLBACK_TOOLBAR_WIDTH = 280;
const FALLBACK_TOOLBAR_HEIGHT = 38;

const BUTTON_CLASS =
  'inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-xs font-medium text-text-primary transition-colors duration-fast hover:bg-surface-raised hover:text-accent focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring';

export function SelectionToolbar({
  selection,
  onReference,
  onAddToJournal,
  onAskAbout,
}: SelectionToolbarProps) {
  const prefersReducedMotion = useReducedMotion();
  const toolbarRef = useRef<HTMLDivElement | null>(null);
  const [size, setSize] = useState({ width: FALLBACK_TOOLBAR_WIDTH, height: FALLBACK_TOOLBAR_HEIGHT });

  const visible = Boolean(selection.text && selection.rect);
  const rect = selection.rect;

  useLayoutEffect(() => {
    if (!visible) return;
    const node = toolbarRef.current;
    if (!node) return;
    const measured = node.getBoundingClientRect();
    if (measured.width > 0 && measured.height > 0) {
      setSize((prev) =>
        prev.width === measured.width && prev.height === measured.height
          ? prev
          : { width: measured.width, height: measured.height },
      );
    }
  }, [visible, selection.text, onReference, onAskAbout]);

  if (typeof document === 'undefined') return null;

  const viewportWidth = typeof window !== 'undefined' ? window.innerWidth : 1024;
  const viewportHeight = typeof window !== 'undefined' ? window.innerHeight : 768;

  let top = VIEWPORT_MARGIN;
  let left = viewportWidth / 2;
  let flippedBelow = false;

  if (rect) {
    flippedBelow = rect.top < FLIP_THRESHOLD_TOP;
    const preferredTop = flippedBelow
      ? rect.bottom + TOOLBAR_GAP
      : rect.top - size.height - TOOLBAR_GAP;
    const maxTop = Math.max(VIEWPORT_MARGIN, viewportHeight - size.height - VIEWPORT_MARGIN);
    top = Math.min(maxTop, Math.max(VIEWPORT_MARGIN, preferredTop));

    const halfWidth = size.width / 2;
    const minLeft = VIEWPORT_MARGIN + halfWidth;
    const maxLeft = Math.max(minLeft, viewportWidth - VIEWPORT_MARGIN - halfWidth);
    const preferredCenter = rect.left + rect.width / 2;
    left = Math.min(maxLeft, Math.max(minLeft, preferredCenter));
  }

  return createPortal(
    <AnimatePresence>
      {visible && rect && (
        <motion.div
          ref={toolbarRef}
          data-placement={flippedBelow ? 'bottom' : 'top'}
          initial={prefersReducedMotion ? undefined : { opacity: 0, y: flippedBelow ? -4 : 4 }}
          animate={prefersReducedMotion ? undefined : { opacity: 1, y: 0 }}
          exit={prefersReducedMotion ? undefined : { opacity: 0, y: flippedBelow ? -4 : 4 }}
          transition={{ duration: 0.12, ease: [0.22, 1, 0.36, 1] }}
          style={{
            position: 'fixed',
            top,
            left,
            transform: 'translateX(-50%)',
            zIndex: 60,
          }}
          className="pointer-events-auto flex items-center gap-0.5 rounded-lg border border-border-default bg-surface-overlay p-1 shadow-lg"
        >
          {onReference && (
            <button
              type="button"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => void onReference(selection.text)}
              className={BUTTON_CLASS}
            >
              <Bookmark className="h-3 w-3" strokeWidth={1.75} />
              Reference
            </button>
          )}
          <button
            type="button"
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => void onAddToJournal(selection.text)}
            className={BUTTON_CLASS}
          >
            <NotebookPen className="h-3 w-3" strokeWidth={1.75} />
            Add to journal
          </button>
          {onAskAbout && (
            <button
              type="button"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onAskAbout(selection.text)}
              className={BUTTON_CLASS}
            >
              <MessageSquare className="h-3 w-3" strokeWidth={1.75} />
              Ask about this
            </button>
          )}
        </motion.div>
      )}
    </AnimatePresence>,
    document.body
  );
}
