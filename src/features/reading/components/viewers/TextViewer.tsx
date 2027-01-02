import { type FC, useEffect, useLayoutEffect, useRef } from 'react';

import { EditorState, RangeSetBuilder } from '@codemirror/state';
import {
  Decoration,
  type DecorationSet,
  EditorView,
  lineNumbers,
  ViewPlugin,
  type ViewUpdate,
} from '@codemirror/view';

import { codeHighlighting } from '@/lib/code/highlight';
import { languageForFence, resolveLanguage } from '@/lib/code/languages';
import { fillLanguageSlot, languageSlot } from '@/lib/code/languageSlot';
import { viewerTheme } from '@/lib/code/viewerTheme';

const sourceworkLineDecoration = Decoration.line({ class: 'sourcework-line' });

function buildSourceworkLineDecorations(view: EditorView): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = view.state.doc.lineAt(pos);
      builder.add(line.from, line.from, sourceworkLineDecoration);
      pos = line.to + 1;
    }
  }
  return builder.finish();
}

/**
 * Marks every rendered viewport line with `.sourcework-line` so
 * `PassageHighlighter` can locate and highlight cited code passages while
 * CodeMirror 6 keeps the document virtualized.
 */
const sourceworkLines = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = buildSourceworkLineDecorations(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) {
        this.decorations = buildSourceworkLineDecorations(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

const textViewerTheme = EditorView.theme({
  '&': {
    fontSize: '0.875rem',
  },
  '.cm-content': {
    padding: '10px 0',
  },
});

function resolveViewerLanguage(language: string | undefined) {
  const trimmed = language?.trim().toLowerCase();
  if (!trimmed || trimmed === 'text' || trimmed === 'plaintext') return null;
  return languageForFence(trimmed) ?? resolveLanguage(`file.${trimmed}`, trimmed);
}

interface TextViewerProps {
  content: string;
  language?: string;
}

export const TextViewer: FC<TextViewerProps> = ({ content, language = 'text' }) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const contentRef = useRef(content);
  const languageRef = useRef(language);

  useLayoutEffect(() => {
    contentRef.current = content;
    languageRef.current = language;
  });

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const resolved = resolveViewerLanguage(languageRef.current);
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: contentRef.current,
        extensions: [
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          EditorView.lineWrapping,
          lineNumbers(),
          languageSlot(resolved),
          codeHighlighting,
          viewerTheme,
          textViewerTheme,
          sourceworkLines,
          EditorView.contentAttributes.of({ 'aria-label': 'File content' }),
        ],
      }),
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== content) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: content },
      });
    }
  }, [content]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    let wanted = true;
    fillLanguageSlot(
      view,
      resolveViewerLanguage(language),
      () => wanted && viewRef.current === view,
    );
    return () => {
      wanted = false;
    };
  }, [language]);

  return (
    <div
      ref={hostRef}
      data-testid="text-viewer"
      className="h-full min-h-0 overflow-hidden rounded-lg border border-[hsl(var(--border-subtle))]"
    />
  );
};
