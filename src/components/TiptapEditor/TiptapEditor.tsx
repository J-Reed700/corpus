import { useCallback, useEffect, useRef } from 'react';

import { useEditor, EditorContent } from '@tiptap/react';
import { Markdown } from 'tiptap-markdown';

import { registerPendingSave } from '@/lib/lifecycle/pendingSaves';
import { findNoteMarks } from '@/utils/chat/noteCitations';

import { createExtensions } from './extensions';
import { CitationMarks, citationMarksKey } from './extensions/citationMarks';
import { getMarkdownFromEditor } from './markdownStorage';
import { BubbleMenuBar, type SelectionAction } from './menus/BubbleMenuBar';
import { SlashMenu, type SlashHandlers } from './menus/SlashMenu';

import type { Editor } from '@tiptap/react';

import './tiptap.css';

/**
 * Coalescing window (ms) for serializing the ProseMirror document back to
 * Markdown during rapid typing bursts. Single discrete edits emit immediately
 * on the leading edge, while sustained keystrokes defer O(document)
 * serialization until typing pauses, blurs, saves, or unmounts.
 */
const SERIALIZE_DEBOUNCE_MS = 150;

export interface TiptapEditorProps {
  value: string;
  onChange: (markdown: string) => void;
  placeholder?: string;
  className?: string;
  /** Accessible name for the editable surface. */
  ariaLabel?: string;
  onWikilinkClick?: (title: string) => void;
  autofocus?: boolean;
  /** Extra verbs for the selection toolbar, after the formatting marks. */
  selectionActions?: SelectionAction[];
  /** Source numbers that should turn `[n]` text into clickable citation chips. */
  citationNumbers?: readonly number[];
  onCitationClick?: (number: number, occurrence: number) => void;
  onCitationHover?: (number: number, occurrence: number, rect: DOMRect) => void;
  onCitationLeave?: () => void;
  /** Called with the live TipTap editor when mounted, and `null` on unmount/destroy. */
  onEditorReady?: (editor: Editor | null) => void;
}

/**
 * Editable Tiptap editor with markdown I/O.
 * Maintains the same value/onChange contract as the old textarea-based MarkdownEditor.
 */
export function TiptapEditor({
  value,
  onChange,
  placeholder,
  className = '',
  ariaLabel,
  onWikilinkClick,
  autofocus = false,
  selectionActions,
  citationNumbers = [],
  onCitationClick,
  onCitationHover,
  onCitationLeave,
  onEditorReady,
}: TiptapEditorProps) {
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const onEditorReadyRef = useRef(onEditorReady);
  onEditorReadyRef.current = onEditorReady;
  const citationNumbersRef = useRef<readonly number[]>(citationNumbers);
  citationNumbersRef.current = citationNumbers;
  const onWikilinkClickRef = useRef(onWikilinkClick);
  onWikilinkClickRef.current = onWikilinkClick;
  const onCitationClickRef = useRef(onCitationClick);
  onCitationClickRef.current = onCitationClick;
  const onCitationHoverRef = useRef(onCitationHover);
  onCitationHoverRef.current = onCitationHover;
  const onCitationLeaveRef = useRef(onCitationLeave);
  onCitationLeaveRef.current = onCitationLeave;
  const citationSignature = citationNumbers.join(',');

  // The slash extension needs its callbacks at `createExtensions` time, and
  // `useEditor` must not be re-created on every keystroke — so the plugin talks
  // to a stable ref that `SlashMenu` fills in.
  const slashHandlers = useRef<SlashHandlers>({
    onStateChange: () => {},
    onKeyDown: () => false,
  });
  const lastEmittedMarkdownRef = useRef<string>(value);
  const lastEditorRef = useRef<Editor | null>(null);
  const activeEditorRef = useRef<Editor | null>(null);
  const serializeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inEditBurstRef = useRef(false);
  const dirtySerializeRef = useRef(false);

  const clearSerializeTimer = useCallback(() => {
    if (serializeTimerRef.current !== null) {
      clearTimeout(serializeTimerRef.current);
      serializeTimerRef.current = null;
    }
  }, []);

  const emitMarkdown = useCallback((targetEditor: Editor) => {
    const markdown = getMarkdownFromEditor(targetEditor);
    if (markdown === lastEmittedMarkdownRef.current) return;
    lastEmittedMarkdownRef.current = markdown;
    onChangeRef.current(markdown);
  }, []);

  const flushPendingMarkdown = useCallback(
    (targetEditor?: Editor | null, allowDuringDestroy = false) => {
      clearSerializeTimer();
      inEditBurstRef.current = false;
      if (!dirtySerializeRef.current) return;
      dirtySerializeRef.current = false;
      const current = targetEditor ?? activeEditorRef.current;
      if (!current || (!allowDuringDestroy && current.isDestroyed)) return;
      emitMarkdown(current);
    },
    [clearSerializeTimer, emitMarkdown],
  );

  const handleUpdate = useCallback(({ editor: targetEditor }: { editor: Editor }) => {
    activeEditorRef.current = targetEditor;
    if (!inEditBurstRef.current) {
      inEditBurstRef.current = true;
      dirtySerializeRef.current = false;
      emitMarkdown(targetEditor);
    } else {
      dirtySerializeRef.current = true;
    }
    clearSerializeTimer();
    serializeTimerRef.current = setTimeout(() => {
      serializeTimerRef.current = null;
      inEditBurstRef.current = false;
      if (!dirtySerializeRef.current) return;
      dirtySerializeRef.current = false;
      const current = activeEditorRef.current;
      if (!current || current.isDestroyed) return;
      emitMarkdown(current);
    }, SERIALIZE_DEBOUNCE_MS);
  }, [clearSerializeTimer, emitMarkdown]);

  const handleBlur = useCallback(({ editor: targetEditor }: { editor: Editor }) => {
    flushPendingMarkdown(targetEditor);
  }, [flushPendingMarkdown]);

  const handleDestroy = useCallback(() => {
    // Tiptap sets `editor.destroyed = true` right before emitting `destroy`,
    // while `extensionStorage` (tiptap-markdown serializer) is still intact.
    flushPendingMarkdown(activeEditorRef.current, true);
  }, [flushPendingMarkdown]);

  const editor = useEditor({
    extensions: [
      ...createExtensions({
        placeholder,
        // The plugin keeps the handler it is built with, so it gets one that
        // reads the latest. Without any, links are not made clickable.
        onWikilinkClick: onWikilinkClick ? (title) => onWikilinkClickRef.current?.(title) : undefined,
        slashMenu: {
          onStateChange: (state) => slashHandlers.current.onStateChange(state),
          onKeyDown: (key) => slashHandlers.current.onKeyDown(key),
        },
      }),
      CitationMarks.configure({
        isCitation: (number) => citationNumbersRef.current.includes(number),
        findMarks: findNoteMarks,
        onCitationClick: (number, occurrence) => onCitationClickRef.current?.(number, occurrence),
        onCitationHover: (number, occurrence, rect) => onCitationHoverRef.current?.(number, occurrence, rect),
        onCitationLeave: () => onCitationLeaveRef.current?.(),
      }),
      Markdown.configure({
        html: false,
        transformPastedText: true,
        transformCopiedText: true,
      }),
    ],
    content: value,
    editable: true,
    autofocus: autofocus ? 'end' : false,
    onUpdate: handleUpdate,
    onBlur: handleBlur,
    onDestroy: handleDestroy,
    editorProps: {
      attributes: {
        class: `tiptap-editor focus:outline-hidden ${className}`,
        role: 'textbox',
        'aria-multiline': 'true',
        ...(ariaLabel ? { 'aria-label': ariaLabel } : {}),
      },
      handleKeyDown: (_view, event) => {
        if ((event.metaKey || event.ctrlKey) && !event.altKey && event.key.toLowerCase() === 's') {
          flushPendingMarkdown();
        }
        return false;
      },
    },
  });

  useEffect(() => {
    activeEditorRef.current = editor && !editor.isDestroyed ? editor : null;
  }, [editor]);

  useEffect(() => {
    // useEditor can replace an instance after this render captured it. Wait
    // for the replacement render before syncing the latest external value.
    if (!editor || editor.isDestroyed) return;
    const isNewEditor = lastEditorRef.current !== editor;
    lastEditorRef.current = editor;
    if (!isNewEditor && value === lastEmittedMarkdownRef.current) return;
    clearSerializeTimer();
    inEditBurstRef.current = false;
    dirtySerializeRef.current = false;
    const currentMd = getMarkdownFromEditor(editor);
    if (currentMd !== value) {
      // Loading content is not an edit; suppress updates on this transaction.
      editor.commands.setContent(value, { emitUpdate: false });
    }
    lastEmittedMarkdownRef.current = value;
  }, [editor, value, clearSerializeTimer]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    editor.view.dispatch(editor.state.tr.setMeta(citationMarksKey, citationSignature));
  }, [editor, citationSignature]);

  useEffect(() => registerPendingSave(async () => {
    flushPendingMarkdown();
    return true;
  }), [flushPendingMarkdown]);

  useEffect(() => {
    onEditorReadyRef.current?.(editor && !editor.isDestroyed ? editor : null);
    return () => {
      flushPendingMarkdown(editor);
      onEditorReadyRef.current?.(null);
    };
  }, [editor, flushPendingMarkdown]);

  if (!editor) return null;

  return (
    <>
      <EditorContent editor={editor} />
      <BubbleMenuBar editor={editor} selectionActions={selectionActions} />
      <SlashMenu editor={editor} handlersRef={slashHandlers} />
    </>
  );
}

TiptapEditor.displayName = 'TiptapEditor';
