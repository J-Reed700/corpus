import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import {
  acceptChunk,
  getChunks,
  goToNextChunk,
  goToPreviousChunk,
  MergeView,
  rejectChunk,
  unifiedMergeView,
} from '@codemirror/merge';
import { EditorView } from '@codemirror/view';
import { ArrowLeft, ArrowRight, ChevronDown, ChevronUp, Columns2, Rows2, TriangleAlert } from 'lucide-react';

import { codeHighlighting } from '@/lib/code/highlight';
import { resolveLanguage } from '@/lib/code/languages';
import { fillLanguageSlot, languageSlot } from '@/lib/code/languageSlot';
import { viewerTheme } from '@/lib/code/viewerTheme';
import { cn } from '@/lib/dom/utils';

import { editingExtension, readOnlyExtension } from '../editor/editingExtension';
import { toEditorText } from '../model/lineText';

export interface MergeCompareProps {
  path: string;
  /** The file as it is on disk now: shown on the left, as it is. */
  disk: string;
  /** The text being saved: on the right, to edit into what to keep. */
  mine: string;
  /** What the right side reads now. */
  onChange: (text: string) => void;
  /** ⌘S in the right side. */
  onSave: () => void;
}

type CompareMode = 'split' | 'unified';

function createRevertButton(): HTMLElement {
  const button = document.createElement('button');
  button.type = 'button';
  button.title = 'Accept disk chunk into your version';
  button.setAttribute('aria-label', 'Accept Left (Disk)');
  button.textContent = '→';
  return button;
}

/**
 * Side-by-side (or unified) conflict comparison and merge editor.
 *
 * External `disk` prop updates never silently rebuild the editor or wipe user
 * edits in the right pane: clean sessions update the disk pane in place, while
 * dirty sessions surface an explicit reload/rebase prompt.
 */
export function MergeCompare({ path, disk, mine, onChange, onSave }: MergeCompareProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const splitRef = useRef<MergeView | null>(null);
  const unifiedRef = useRef<EditorView | null>(null);

  const [mode, setMode] = useState<CompareMode>('split');
  // Preserve initial & live user text across external `disk` updates so merged edits are never wiped.
  const initialMineRef = useRef(mine);
  const currentMineRef = useRef(mine);
  const appliedDiskRef = useRef(toEditorText(disk));
  const dirtyRef = useRef(false);
  const [pendingDisk, setPendingDisk] = useState<string | null>(null);
  const [chunkCount, setChunkCount] = useState(0);

  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  useLayoutEffect(() => {
    onChangeRef.current = onChange;
    onSaveRef.current = onSave;
  });

  const syncChunkCount = useCallback((view: EditorView | null) => {
    if (!view) {
      setChunkCount(0);
      return;
    }
    setChunkCount(getChunks(view.state)?.chunks.length ?? 0);
  }, []);

  const handleUserChange = useCallback(
    (text: string) => {
      dirtyRef.current = true;
      currentMineRef.current = text;
      onChangeRef.current(text);
    },
    [],
  );

  // Build editor only when `path` or `mode` changes — never on `disk` or `mine` prop updates.
  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const language = resolveLanguage(path, null);
    const common = [codeHighlighting, viewerTheme, languageSlot(language)];
    const startMine = dirtyRef.current ? currentMineRef.current : initialMineRef.current;
    const startDisk = appliedDiskRef.current;
    let alive = true;

    if (mode === 'split') {
      const merge = new MergeView({
        parent: host,
        a: {
          doc: startDisk,
          extensions: [
            common,
            readOnlyExtension,
            EditorView.contentAttributes.of({ 'aria-label': `${path} on disk`, tabindex: '0' }),
          ],
        },
        b: {
          doc: startMine,
          extensions: [
            common,
            editingExtension({
              onSave: () => onSaveRef.current(),
              onChange: (text) => {
                handleUserChange(text);
                syncChunkCount(merge.b);
              },
            }),
            EditorView.contentAttributes.of({ 'aria-label': `${path}, your version` }),
          ],
        },
        highlightChanges: true,
        gutter: true,
        revertControls: 'a-to-b',
        renderRevertControl: createRevertButton,
      });
      splitRef.current = merge;
      unifiedRef.current = null;
      fillLanguageSlot(merge.a, language, () => alive);
      fillLanguageSlot(merge.b, language, () => alive);
      syncChunkCount(merge.b);
      return () => {
        alive = false;
        splitRef.current = null;
        merge.destroy();
      };
    }

    const view = new EditorView({
      parent: host,
      doc: startMine,
      extensions: [
        common,
        unifiedMergeView({
          original: startDisk,
          highlightChanges: true,
          gutter: true,
          mergeControls: true,
        }),
        editingExtension({
          onSave: () => onSaveRef.current(),
          onChange: (text) => {
            handleUserChange(text);
            syncChunkCount(view);
          },
        }),
        EditorView.contentAttributes.of({ 'aria-label': `${path}, your version` }),
      ],
    });
    unifiedRef.current = view;
    splitRef.current = null;
    fillLanguageSlot(view, language, () => alive);
    syncChunkCount(view);
    return () => {
      alive = false;
      unifiedRef.current = null;
      view.destroy();
    };
  }, [handleUserChange, mode, path, syncChunkCount]);

  // Handle external `disk` updates safely without wiping `merged.current`.
  useEffect(() => {
    const normalizedDisk = toEditorText(disk);
    if (normalizedDisk === appliedDiskRef.current) return;

    if (dirtyRef.current) {
      // User already edited the merge buffer: ask explicitly instead of silently overwriting.
      setPendingDisk(normalizedDisk);
      return;
    }

    appliedDiskRef.current = normalizedDisk;
    const split = splitRef.current;
    if (split) {
      split.a.dispatch({
        changes: { from: 0, to: split.a.state.doc.length, insert: normalizedDisk },
      });
      syncChunkCount(split.b);
    }
  }, [disk, syncChunkCount]);

  const reloadDiskSide = useCallback(() => {
    if (pendingDisk === null) return;
    appliedDiskRef.current = pendingDisk;
    setPendingDisk(null);
    const split = splitRef.current;
    if (split) {
      split.a.dispatch({
        changes: { from: 0, to: split.a.state.doc.length, insert: pendingDisk },
      });
      syncChunkCount(split.b);
    } else if (unifiedRef.current) {
      // Switch mode cycle isn't needed; re-applying via unified rebuild would be done on next toggle.
      setMode('split');
    }
  }, [pendingDisk, syncChunkCount]);

  const resetToDisk = useCallback(() => {
    if (pendingDisk === null) return;
    const nextDisk = pendingDisk;
    appliedDiskRef.current = nextDisk;
    dirtyRef.current = false;
    currentMineRef.current = nextDisk;
    setPendingDisk(null);
    onChangeRef.current(nextDisk);
    const split = splitRef.current;
    if (split) {
      split.a.dispatch({ changes: { from: 0, to: split.a.state.doc.length, insert: nextDisk } });
      split.b.dispatch({ changes: { from: 0, to: split.b.state.doc.length, insert: nextDisk } });
      syncChunkCount(split.b);
    } else if (unifiedRef.current) {
      const view = unifiedRef.current;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: nextDisk } });
      syncChunkCount(view);
    }
  }, [pendingDisk, syncChunkCount]);

  const activeRightView = () => splitRef.current?.b ?? unifiedRef.current;

  const jumpChunk = (direction: -1 | 1) => {
    const view = activeRightView();
    if (!view) return;
    if (direction === 1) goToNextChunk(view);
    else goToPreviousChunk(view);
    view.focus();
  };

  /** Copies the active/nearest chunk from Left (Disk) into Right (Your version). */
  const handleAcceptLeft = () => {
    const split = splitRef.current;
    if (split) {
      const info = getChunks(split.b.state);
      if (!info || info.chunks.length === 0) return;
      const head = split.b.state.selection.main.head;
      const target =
        info.chunks.find((chunk) => head >= chunk.fromB && head <= Math.max(chunk.toB, chunk.endB)) ??
        info.chunks.find((chunk) => chunk.fromB >= head) ??
        info.chunks[0];
      if (!target) return;
      const diskSlice = split.a.state.doc.sliceString(target.fromA, target.endA);
      let insert = diskSlice;
      const from = target.fromB;
      let to = target.endB;
      if (target.fromA === target.toA && target.toB > target.endB) {
        // Pure addition in B: remove trailing newline too so no blank line remains.
        to = Math.min(split.b.state.doc.length, target.toB);
        insert = '';
      } else if (target.fromB === target.toB && target.toA > target.endA && from < split.b.state.doc.length) {
        insert = `${diskSlice}\n`;
      }
      split.b.dispatch({ changes: { from, to, insert } });
      syncChunkCount(split.b);
      return;
    }
    const unified = unifiedRef.current;
    if (unified) {
      rejectChunk(unified);
      syncChunkCount(unified);
    }
  };

  /** Keeps Right (Your version) for the active hunk (`acceptChunk` in unified mode; advances in split mode). */
  const handleAcceptRight = () => {
    const unified = unifiedRef.current;
    if (unified) {
      acceptChunk(unified);
      syncChunkCount(unified);
      return;
    }
    const split = splitRef.current;
    if (split) {
      goToNextChunk(split.b);
      split.b.focus();
    }
  };

  return (
    <div className="flex flex-col gap-1.5">
      {pendingDisk !== null && (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-warning/40 bg-warning-muted/60 px-3 py-1.5 text-xs text-text-primary"
        >
          <span className="flex items-center gap-1.5">
            <TriangleAlert className="h-3.5 w-3.5 shrink-0 text-warning-fg" aria-hidden="true" />
            <span>The file changed on disk again. Your merged edits are preserved.</span>
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={reloadDiskSide}
              className="rounded-sm border border-border-default bg-surface px-2 py-0.5 text-xxs font-medium text-text-primary hover:bg-surface-raised focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring"
            >
              Reload disk side
            </button>
            <button
              type="button"
              onClick={resetToDisk}
              className="rounded-sm px-2 py-0.5 text-xxs font-medium text-danger-fg hover:bg-danger-muted focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring"
            >
              Reset to disk
            </button>
          </div>
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 px-1">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={chunkCount === 0}
            onClick={() => jumpChunk(-1)}
            title="Previous conflict hunk"
            className="inline-flex h-6 items-center gap-1 rounded-sm border border-border-subtle bg-surface px-1.5 text-xxs text-text-secondary hover:text-text-primary disabled:opacity-40"
          >
            <ChevronUp className="h-3 w-3" aria-hidden="true" />
            Prev
          </button>
          <button
            type="button"
            disabled={chunkCount === 0}
            onClick={() => jumpChunk(1)}
            title="Next conflict hunk"
            className="inline-flex h-6 items-center gap-1 rounded-sm border border-border-subtle bg-surface px-1.5 text-xxs text-text-secondary hover:text-text-primary disabled:opacity-40"
          >
            <ChevronDown className="h-3 w-3" aria-hidden="true" />
            Next
          </button>
          <span className="h-3.5 w-px bg-border-subtle" aria-hidden="true" />
          <button
            type="button"
            disabled={chunkCount === 0}
            onClick={handleAcceptLeft}
            title="Take the disk version for the active hunk"
            className="inline-flex h-6 items-center gap-1 rounded-sm border border-border-subtle bg-surface px-2 text-xxs font-medium text-text-secondary hover:border-border-default hover:text-text-primary disabled:opacity-40"
          >
            <ArrowRight className="h-3 w-3 text-accent" aria-hidden="true" />
            Accept Left
          </button>
          <button
            type="button"
            disabled={chunkCount === 0}
            onClick={handleAcceptRight}
            title="Keep your version for the active hunk"
            className="inline-flex h-6 items-center gap-1 rounded-sm border border-border-subtle bg-surface px-2 text-xxs font-medium text-text-secondary hover:border-border-default hover:text-text-primary disabled:opacity-40"
          >
            <ArrowLeft className="h-3 w-3 text-success-fg" aria-hidden="true" />
            Accept Right
          </button>
        </div>

        <div className="flex items-center gap-2">
          <span className="font-mono text-xxs tabular-nums text-text-muted">
            {chunkCount === 0 ? 'No differences' : `${chunkCount} ${chunkCount === 1 ? 'hunk' : 'hunks'}`}
          </span>
          <div
            role="tablist"
            aria-label="Compare layout"
            className="inline-flex items-center gap-0.5 rounded-sm bg-[hsl(var(--text-primary)/0.06)] p-0.5"
          >
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'split'}
              onClick={() => setMode('split')}
              className={cn(
                'inline-flex h-5 items-center gap-1 rounded-[3px] px-1.5 text-xxs font-medium',
                mode === 'split' ? 'bg-surface text-text-primary shadow-control' : 'text-text-muted hover:text-text-primary',
              )}
            >
              <Columns2 className="h-3 w-3" aria-hidden="true" />
              Split
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'unified'}
              onClick={() => setMode('unified')}
              className={cn(
                'inline-flex h-5 items-center gap-1 rounded-[3px] px-1.5 text-xxs font-medium',
                mode === 'unified' ? 'bg-surface text-text-primary shadow-control' : 'text-text-muted hover:text-text-primary',
              )}
            >
              <Rows2 className="h-3 w-3" aria-hidden="true" />
              Unified
            </button>
          </div>
        </div>
      </div>

      {mode === 'split' && (
        <div className="grid grid-cols-2 gap-2 px-1 text-xs font-medium text-text-muted">
          <span>On disk</span>
          <span>Your version</span>
        </div>
      )}
      <div ref={hostRef} className="h-[52vh] overflow-auto rounded-md border border-border-subtle bg-[var(--code-bg)]" />
    </div>
  );
}
