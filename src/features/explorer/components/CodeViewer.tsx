import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';

import { bracketMatching, codeFolding, foldGutter, foldKeymap } from '@codemirror/language';
import { openSearchPanel } from '@codemirror/search';
import { Compartment, EditorState, type Extension, type StateEffect, type Text } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { createPortal } from 'react-dom';

import type { ExplorerLineRange } from '@/features/explorer/stores/explorerStore';
import { readOnlyExtension } from '@/features/file-edit';
import { findPanel } from '@/lib/code/findPanel';
import { gutterMarks, setGutterMarks, type GutterMark } from '@/lib/code/gutterMarks';
import { codeHighlighting } from '@/lib/code/highlight';
import { icon, icons } from '@/lib/code/icons';
import { inlineBlocks, setInlineBlocks, type InlineBlock } from '@/lib/code/inlineBlocks';
import { resolveLanguage } from '@/lib/code/languages';
import { fillLanguageSlot, languageSlot } from '@/lib/code/languageSlot';
import { lineSelection, selectedLines, setLineSelection } from '@/lib/code/lineSelection';
import { lineTooltip, setTooltipLine } from '@/lib/code/lineTooltip';
import { rangeHighlight, rangeHighlightField, revealLines, setRangeHighlight } from '@/lib/code/rangeHighlight';
import { activeTextSelection, textPicking } from '@/lib/code/textPicking';
import { viewerTheme } from '@/lib/code/viewerTheme';

import './explorer.css';

export interface CodeContextMenuInfo {
  x: number;
  y: number;
  range: ExplorerLineRange;
  selectedText: string;
}

export interface CodeViewerProps {
  path: string;
  text: string;
  /** The backend's language name for the file (`rust`, `tsx`, …), used when the path alone does not say. */
  language: string | null;
  /** Lines the reader picked in the gutter or by selecting text. */
  selection: ExplorerLineRange | null;
  /** Lines an answer pointed at; scrolled to whenever `highlightNonce` changes. */
  highlight: ExplorerLineRange | null;
  highlightNonce: number | null;
  onSelectLines: (_range: ExplorerLineRange | null) => void;
  /** Right-click in the code view; receives coordinates, target line range, and text to copy. */
  onCodeContextMenu?: (_info: CodeContextMenuInfo) => void;
  /** What a reader can do with the lines they picked: shown under them while they are picked. */
  selectionActions?: ReactNode;
  /** Marks beside the line numbers, one for each annotated range of the file. */
  marks?: readonly GutterMark[];
  /** A mark was pressed, by its `id`. */
  onPressMark?: (_id: string) => void;
  /** Where content sits under a line; `renderInline` says what the content of each is. Keep the list as it is until a block comes or goes. */
  inlines?: readonly InlineBlock[];
  renderInline?: (_id: string) => ReactNode;
  /**
   * What makes the file editable (the file editor's extension): the viewer is read-only without it,
   * and gains or loses it in place, so its scroll, folds and marks stay. While it is set `text` is
   * only where the document starts, and what is typed is the editor's own: keep `text` as it is
   * until the document is to be replaced.
   */
  editing?: Extension | null;
  /** Wrap long lines to the viewer's width instead of scrolling horizontally. */
  wrap?: boolean;
}

function foldMarker(open: boolean): HTMLElement {
  const marker = document.createElement('span');
  marker.className = open ? 'cm-fold-marker' : 'cm-fold-marker cm-fold-marker-closed';
  marker.title = open ? 'Fold' : 'Unfold';
  marker.append(icon(open ? icons.chevronDown : icons.chevronRight, 12, 2.25));
  return marker;
}

/** Folding by the language's structure, with chevrons beside the numbers. */
const folding: Extension = [
  codeFolding(),
  foldGutter({ markerDOM: foldMarker }),
  keymap.of(foldKeymap),
];

/** The part of the editor that is editable or not, swapped without rebuilding the view. */
const editableSlot = new Compartment();

/** Whether long lines wrap to the viewer's width, swapped without rebuilding the view. */
const wrapSlot = new Compartment();
const wrapping = (on: boolean): Extension => (on ? EditorView.lineWrapping : []);

/** Whether a key press belongs to something else: a field being typed in, or a dialog. */
const ownedElsewhere = (target: EventTarget | null) =>
  target instanceof Element && Boolean(target.closest('input, textarea, select, [contenteditable="true"], [role="dialog"]'));

/** Targets inside the viewer where right-click should keep native or component behavior. */
const CONTEXT_MENU_IGNORED =
  '.cm-search, .cm-panels, .cm-inline-block, input, textarea, select, [role="dialog"], [role="alertdialog"], [role="menu"]';

function linesText(doc: Text, range: ExplorerLineRange): string {
  const start = Math.max(1, Math.min(range.startLine, doc.lines));
  const end = Math.max(start, Math.min(range.endLine, doc.lines));
  return doc.sliceString(doc.line(start).from, doc.line(end).to);
}

/** What the editor shows of the line props before they are first drawn into it. */
const NOTHING_DRAWN = { selection: undefined, highlight: undefined, marks: undefined, inlines: undefined, actionsLine: undefined } as const;

/** Computes a minimal incremental replacement range between two documents. */
function incrementalTextChange(current: Text, next: Text): { from: number; to: number; insert: string } | null {
  if (current.eq(next)) return null;
  const oldStr = current.toString();
  const newStr = next.toString();
  const minLen = Math.min(oldStr.length, newStr.length);
  let start = 0;
  while (start < minLen && oldStr.charCodeAt(start) === newStr.charCodeAt(start)) {
    start += 1;
  }
  let endOld = oldStr.length;
  let endNew = newStr.length;
  while (
    endOld > start
    && endNew > start
    && oldStr.charCodeAt(endOld - 1) === newStr.charCodeAt(endNew - 1)
  ) {
    endOld -= 1;
    endNew -= 1;
  }
  return { from: start, to: endOld, insert: newStr.slice(start, endNew) };
}

/** Determines the 1-based line under a contextmenu event, or `null` when invoked without pointer coordinates. */
function contextMenuLine(view: EditorView, event: MouseEvent): number | null {
  if (event.target instanceof Element) {
    const lineElement = event.target.closest('.cm-line');
    if (lineElement && view.contentDOM.contains(lineElement)) {
      try {
        return view.state.doc.lineAt(view.posAtDOM(lineElement)).number;
      } catch {
        // Fall through to coordinate lookup.
      }
    }
  }
  if (event.clientX === 0 && event.clientY === 0) return null;
  return view.state.doc.lineAt(view.lineBlockAtHeight(event.clientY - view.documentTop).from).number;
}

/**
 * The read-only file view: CodeMirror with line numbers, gutter and text selection,
 * the lines an answer points at, folding, bracket matching and ⌘F search.
 * The grammar loads on first use and colors the text in place.
 */
export function CodeViewer({
  path,
  text,
  language,
  selection,
  highlight,
  highlightNonce,
  onSelectLines,
  onCodeContextMenu,
  selectionActions,
  marks,
  onPressMark,
  inlines,
  renderInline,
  editing,
  wrap = false,
}: CodeViewerProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  // The editor that is showing now, which what the owner gives the viewer (marks, blocks, the pick) is put into: it
  // follows every editor there is, whatever made a new one, so none is left without them.
  const [editor, setEditor] = useState<EditorView | null>(null);
  // The gutter reads the latest callbacks, and a rebuilt view the latest editing, without rebuilding the editor.
  const onSelectRef = useRef(onSelectLines);
  const onContextMenuRef = useRef(onCodeContextMenu);
  /** Whether the current line pick came from highlighting code text (cleared by clicking elsewhere). */
  const pickedByTextRef = useRef(false);
  // A new editor starts from the latest language; a change of it alone is
  // applied to the open editor, below.
  const languageRef = useRef(language);
  const onPressMarkRef = useRef(onPressMark);
  const editingRef = useRef(editing);
  const wrapRef = useRef(wrap);
  const textRef = useRef(text);
  useLayoutEffect(() => {
    onSelectRef.current = onSelectLines;
    onContextMenuRef.current = onCodeContextMenu;
    languageRef.current = language;
    onPressMarkRef.current = onPressMark;
    editingRef.current = editing;
    wrapRef.current = wrap;
    textRef.current = text;
  });
  // Counts the times the view is to be made again for a text it does not hold.
  const [builds, setBuilds] = useState(0);
  // The elements the editor draws for the blocks under lines, which `renderInline` fills, and the one the actions sit in.
  const [blockHosts, setBlockHosts] = useState<ReadonlyMap<string, HTMLElement>>(() => new Map());
  const [actionsHost] = useState(() => document.createElement('div'));
  const hostBlock = useCallback((id: string, element: HTMLElement | null) => {
    setBlockHosts((current) => {
      if (element ? current.get(id) === element : !current.has(id)) return current;
      const next = new Map(current);
      if (element) next.set(id, element);
      else next.delete(id);
      return next;
    });
  }, []);

  const appliedRef = useRef<{
    editor: EditorView;
    editing: Extension | null | undefined;
    wrap: boolean;
    selection: ExplorerLineRange | null | undefined;
    highlight: ExplorerLineRange | null | undefined;
    marks: readonly GutterMark[] | undefined;
    inlines: readonly InlineBlock[] | undefined;
    actionsLine: number | null | undefined;
  } | null>(null);

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const codeLanguage = resolveLanguage(path, languageRef.current);
    const initialWrap = wrapRef.current;
    const initialEditing = editingRef.current;
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: textRef.current,
        extensions: [
          gutterMarks({ onPress: (id) => onPressMarkRef.current?.(id), shape: icons.gitBranch }),
          lineSelection({
            onSelect: (range) => {
              pickedByTextRef.current = false;
              onSelectRef.current(range);
            },
            className: 'cm-explorer-selected',
            // A line an answer points at shows as pointed at, not as picked.
            exclude: rangeHighlightField,
          }),
          textPicking(
            (range) => {
              pickedByTextRef.current = true;
              onSelectRef.current(range);
            },
            {
              readOnlyOnly: true,
              onClear: () => {
                if (!pickedByTextRef.current) return;
                pickedByTextRef.current = false;
                onSelectRef.current(null);
              },
            },
          ),
          EditorView.domEventHandlers({
            contextmenu(event, view) {
              const handler = onContextMenuRef.current;
              // Leave the native context menu (Cut, Copy, Paste, etc.) intact in Edit mode.
              if (!handler || view.state.facet(EditorView.editable)) return false;
              if (event.target instanceof Element && event.target.closest(CONTEXT_MENU_IGNORED)) {
                return false;
              }
              const existing = selectedLines(view.state);
              const clickedLine = contextMenuLine(view, event);
              const active = activeTextSelection(view);
              const inRange = (line: number | null, r: ExplorerLineRange) =>
                line === null || (line >= r.startLine && line <= r.endLine);

              let range: ExplorerLineRange;
              let selectedText: string;

              // Preserve an existing picked range when right-clicking inside it:
              // - Gutter picks stay whole-line even when macOS WebKit auto-selects the word under the pointer.
              // - Broader multi-line picks are never shrunk by WebKit's auto-selected single word.
              const keepExisting =
                existing !== null &&
                inRange(clickedLine, existing) &&
                (!pickedByTextRef.current ||
                  !active ||
                  !inRange(clickedLine, active.range) ||
                  existing.startLine < active.range.startLine ||
                  existing.endLine > active.range.endLine);

              if (keepExisting) {
                range = existing;
                selectedText = linesText(view.state.doc, existing);
              } else if (active && inRange(clickedLine, active.range)) {
                range = active.range;
                selectedText = active.text;
                if (existing?.startLine !== range.startLine || existing.endLine !== range.endLine) {
                  pickedByTextRef.current = true;
                  onSelectRef.current(range);
                }
              } else {
                // Right-click landed outside any existing pick or highlight: target only the clicked line.
                const line = clickedLine ?? 1;
                range = { startLine: line, endLine: line };
                selectedText = linesText(view.state.doc, range);
                pickedByTextRef.current = false;
                onSelectRef.current(range);
              }
              event.preventDefault();
              handler({ x: event.clientX, y: event.clientY, range, selectedText });
              return true;
            },
          }),
          folding,
          languageSlot(codeLanguage),
          codeHighlighting,
          bracketMatching(),
          findPanel(),
          viewerTheme,
          rangeHighlight({ className: 'cm-explorer-highlight' }),
          inlineBlocks({ onHost: hostBlock }),
          lineTooltip(actionsHost),
          wrapSlot.of(wrapping(initialWrap)),
          editableSlot.of(initialEditing ?? readOnlyExtension),
          // Focusable, so ⌘F and the fold keys reach it after a click.
          EditorView.contentAttributes.of({ 'aria-label': `Contents of ${path}`, tabindex: '0' }),
        ],
      }),
    });
    viewRef.current = view;
    appliedRef.current = {
      editor: view,
      editing: initialEditing,
      wrap: initialWrap,
      ...NOTHING_DRAWN,
    };
    setEditor(view);
    return () => {
      view.destroy();
      viewRef.current = null;
      appliedRef.current = null;
      setEditor(null);
    };
  }, [actionsHost, hostBlock, path, builds]);

  // Update read-only text in place with an incremental `changes` transaction so
  // scroll, folds, and the EditorView stay intact. While editing is active, an
  // external replacement rebuilds the editor to reset undo history cleanly.
  useLayoutEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const nextDoc = view.state.toText(text);
    if (view.state.doc.eq(nextDoc)) return;
    if (editingRef.current) {
      setBuilds((count) => count + 1);
      return;
    }
    // If edit mode is exiting in this same render, defer resetting the doc to
    // the batched effect below so `editableSlot.reconfigure(readOnlyExtension)`
    // and the doc replacement apply atomically without firing `onChange`.
    if (view.state.facet(EditorView.editable)) {
      return;
    }
    const change = incrementalTextChange(view.state.doc, nextDoc);
    if (change) {
      view.dispatch({ changes: change });
      // The editor moved its decorations along with the text, but the props count lines in the
      // new one: have the effect below draw them again where the props say.
      if (appliedRef.current) {
        appliedRef.current = { ...appliedRef.current, ...NOTHING_DRAWN };
      }
    }
  }, [text]);

  // The grammar loads after the text shows, and a new language for the same
  // file recolors the open editor: its marks, folds and scroll stay put.
  useEffect(() => {
    if (!editor) return;
    let wanted = true;
    fillLanguageSlot(editor, resolveLanguage(path, language), () => wanted && viewRef.current === editor);
    return () => {
      wanted = false;
    };
  }, [editor, language, path]);

  // Batch initial and updated compartment / decoration effects into a single
  // CodeMirror transaction so mount and prop updates trigger one layout pass.
  const actionsLine = selection && selectionActions ? selection.endLine : null;
  useEffect(() => {
    if (!editor) return;
    const prev = appliedRef.current?.editor === editor ? appliedRef.current : null;
    const effects: StateEffect<unknown>[] = [];

    const ending = Boolean(prev?.editing) && !editing;

    let pendingChanges: { from: number; to: number; insert: Text } | undefined;
    if (!prev || prev.editing !== editing) {
      if (prev) {
        effects.push(editableSlot.reconfigure(editing ?? readOnlyExtension));
      }
      const shown = editor.state.doc;
      const wanted = editor.state.toText(text);
      if (ending && !shown.eq(wanted)) {
        pendingChanges = { from: 0, to: shown.length, insert: wanted };
      }
    }

    if (prev && prev.wrap !== wrap) {
      effects.push(wrapSlot.reconfigure(wrapping(wrap)));
    }

    if (prev?.selection !== selection || prev?.highlight !== highlight) {
      if (selection === null) pickedByTextRef.current = false;
      effects.push(setLineSelection.of(selection), setRangeHighlight.of(highlight));
    }

    if (prev?.marks === undefined || prev.marks !== marks) {
      effects.push(setGutterMarks.of(marks ?? []));
    }

    if (prev?.inlines === undefined || prev.inlines !== inlines) {
      effects.push(setInlineBlocks.of(inlines ?? []));
    }

    if (prev?.actionsLine !== actionsLine) {
      effects.push(setTooltipLine.of(actionsLine));
    }

    appliedRef.current = {
      editor,
      editing,
      wrap,
      selection,
      highlight,
      marks,
      inlines,
      actionsLine,
    };

    if (effects.length > 0 || pendingChanges) {
      editor.dispatch({
        ...(effects.length > 0 ? { effects } : {}),
        ...(pendingChanges ? { changes: pendingChanges } : {}),
      });
    }
  }, [editor, editing, text, wrap, selection, highlight, marks, inlines, actionsLine]);

  // Scroll to a reference each time one is revealed, even the same one twice,
  // opening any fold that hides it.
  useEffect(() => {
    if (!editor || !highlight || highlightNonce === null) return;
    revealLines(editor, highlight);
  }, [editor, highlightNonce, highlight]);

  // ⌘F finds in the open file from anywhere on the page, unless the reader
  // is typing somewhere else (the chat composer) or working in a dialog.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const view = viewRef.current;
      if (!view || event.defaultPrevented || event.altKey || event.shiftKey) return;
      if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'f') return;
      // The editor itself is a field being typed in, and finding in it is what ⌘F is for.
      const inEditor = event.target instanceof Node && view.dom.contains(event.target);
      if (ownedElsewhere(event.target) && !inEditor) return;
      event.preventDefault();
      openSearchPanel(view);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  return (
    <>
      <div ref={hostRef} data-explorer-code="" className="explorer-code h-full min-h-0 overflow-hidden" />
      {actionsLine !== null && createPortal(selectionActions, actionsHost)}
      {inlines?.map((block) => {
        const element = blockHosts.get(block.id);
        return element ? createPortal(renderInline?.(block.id), element, block.id) : null;
      })}
    </>
  );
}
