import { useEffect, useLayoutEffect, useRef, useState } from 'react';

import {
  ArrowDownToLine,
  ArrowLeftToLine,
  ArrowRightToLine,
  ArrowUpToLine,
  Columns2,
  Rows2,
  TableProperties,
  Trash2,
} from 'lucide-react';
import { createPortal } from 'react-dom';

import type { Editor } from '@tiptap/react';

interface TableMenuBarProps {
  editor: Editor;
}

const VIEWPORT_MARGIN = 10;
const BAR_GAP = 6;
const BTN_CLASS =
  'inline-flex h-6 items-center gap-1 rounded px-1.5 text-xxs font-medium text-text-secondary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring';

function findActiveTableElement(editor: Editor): HTMLTableElement | null {
  try {
    const domAtPos = editor.view.domAtPos(editor.state.selection.from);
    let node: Node | null = domAtPos.node;
    while (node) {
      if (node instanceof HTMLTableElement) return node;
      node = node.parentNode;
    }
  } catch {
    return null;
  }
  return null;
}

/**
 * Contextual Table action bar floating cleanly above the active table when
 * the caret is inside any table cell.
 */
export function TableMenuBar({ editor }: TableMenuBarProps) {
  const [visible, setVisible] = useState(false);
  const [position, setPosition] = useState<{ top: number; left: number } | null>(null);
  const barRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    const syncTablePosition = () => {
      if (editor.isDestroyed || !editor.isEditable || !editor.isActive('table')) {
        setVisible(false);
        return;
      }
      const tableEl = findActiveTableElement(editor);
      if (!tableEl) {
        setVisible(false);
        return;
      }
      const rect = tableEl.getBoundingClientRect();
      setVisible(true);
      setPosition({
        top: Math.max(VIEWPORT_MARGIN, rect.top - 36 - BAR_GAP),
        left: Math.max(VIEWPORT_MARGIN, rect.left),
      });
    };
    editor.on('selectionUpdate', syncTablePosition);
    editor.on('transaction', syncTablePosition);
    window.addEventListener('scroll', syncTablePosition, true);
    window.addEventListener('resize', syncTablePosition);
    syncTablePosition();
    return () => {
      editor.off('selectionUpdate', syncTablePosition);
      editor.off('transaction', syncTablePosition);
      window.removeEventListener('scroll', syncTablePosition, true);
      window.removeEventListener('resize', syncTablePosition);
    };
  }, [editor]);

  useLayoutEffect(() => {
    const node = barRef.current;
    if (!node || !visible || !position) return;
    const rect = node.getBoundingClientRect();
    const clampedLeft = Math.min(
      Math.max(VIEWPORT_MARGIN, position.left),
      Math.max(VIEWPORT_MARGIN, window.innerWidth - rect.width - VIEWPORT_MARGIN),
    );
    node.style.left = `${clampedLeft}px`;
    node.style.top = `${position.top}px`;
  }, [position, visible]);

  if (!visible || !position || typeof document === 'undefined') return null;

  const run = (action: () => void) => (event: React.MouseEvent) => {
    event.preventDefault();
    action();
  };

  return createPortal(
    <div
      ref={barRef}
      role="toolbar"
      aria-label="Table actions"
      style={{ position: 'fixed', top: position.top, left: position.left, zIndex: 55 }}
      className="flex flex-wrap items-center gap-0.5 rounded-lg border border-border-default bg-surface-overlay p-1 shadow-md"
    >
      <button
        type="button"
        title="Add row above"
        aria-label="Add row above"
        onMouseDown={run(() => editor.chain().focus().addRowBefore().run())}
        className={BTN_CLASS}
      >
        <ArrowUpToLine className="h-3.5 w-3.5" strokeWidth={1.75} />
        <span>Row+</span>
      </button>
      <button
        type="button"
        title="Add row below"
        aria-label="Add row below"
        onMouseDown={run(() => editor.chain().focus().addRowAfter().run())}
        className={BTN_CLASS}
      >
        <ArrowDownToLine className="h-3.5 w-3.5" strokeWidth={1.75} />
      </button>
      <button
        type="button"
        title="Delete row"
        aria-label="Delete row"
        onMouseDown={run(() => editor.chain().focus().deleteRow().run())}
        className={BTN_CLASS}
      >
        <Rows2 className="h-3.5 w-3.5 text-danger-fg" strokeWidth={1.75} />
      </button>

      <span className="mx-0.5 h-3.5 w-px bg-border-subtle" aria-hidden="true" />

      <button
        type="button"
        title="Add column before"
        aria-label="Add column before"
        onMouseDown={run(() => editor.chain().focus().addColumnBefore().run())}
        className={BTN_CLASS}
      >
        <ArrowLeftToLine className="h-3.5 w-3.5" strokeWidth={1.75} />
        <span>Col+</span>
      </button>
      <button
        type="button"
        title="Add column after"
        aria-label="Add column after"
        onMouseDown={run(() => editor.chain().focus().addColumnAfter().run())}
        className={BTN_CLASS}
      >
        <ArrowRightToLine className="h-3.5 w-3.5" strokeWidth={1.75} />
      </button>
      <button
        type="button"
        title="Delete column"
        aria-label="Delete column"
        onMouseDown={run(() => editor.chain().focus().deleteColumn().run())}
        className={BTN_CLASS}
      >
        <Columns2 className="h-3.5 w-3.5 text-danger-fg" strokeWidth={1.75} />
      </button>

      <span className="mx-0.5 h-3.5 w-px bg-border-subtle" aria-hidden="true" />

      <button
        type="button"
        title="Toggle header row"
        aria-label="Toggle header row"
        onMouseDown={run(() => editor.chain().focus().toggleHeaderRow().run())}
        className={BTN_CLASS}
      >
        <TableProperties className="h-3.5 w-3.5" strokeWidth={1.75} />
        <span>Header</span>
      </button>
      <button
        type="button"
        title="Delete table"
        aria-label="Delete table"
        onMouseDown={run(() => editor.chain().focus().deleteTable().run())}
        className={`${BTN_CLASS} hover:text-danger-fg`}
      >
        <Trash2 className="h-3.5 w-3.5" strokeWidth={1.75} />
      </button>
    </div>,
    document.body,
  );
}
