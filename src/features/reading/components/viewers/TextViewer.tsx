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

import { findPanel } from '@/lib/code/findPanel';
import { codeHighlighting } from '@/lib/code/highlight';
import { languageForFence, resolveLanguage, type CodeLanguage } from '@/lib/code/languages';
import { fillLanguageSlot, languageSlot } from '@/lib/code/languageSlot';
import { viewerTheme } from '@/lib/code/viewerTheme';

interface TextViewerProps {
  content: string;
  language?: string;
}

const sourceworkLineDecoration = Decoration.line({ class: 'sourcework-line' });

/**
 * Marks every rendered line in the active CodeMirror viewport with
 * `sourcework-line` so `PassageHighlighter` can locate and highlight cited
 * passages without disabling CodeMirror's viewport virtualization.
 */
function buildSourceworkLines(view: EditorView): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  for (const { from, to } of view.visibleRanges) {
    for (let pos = from; pos <= to; ) {
      const line = view.state.doc.lineAt(pos);
      builder.add(line.from, line.from, sourceworkLineDecoration);
      pos = line.to + 1;
    }
  }
  return builder.finish();
}

const sourceworkLinesPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;

    constructor(view: EditorView) {
      this.decorations = buildSourceworkLines(view);
    }

    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) {
        this.decorations = buildSourceworkLines(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

const textViewerTheme = EditorView.theme({
  '&': {
    height: 'auto',
    fontSize: '0.875rem',
  },
  '.cm-scroller': {
    maxHeight: '75vh',
    overflow: 'auto',
  },
  '.cm-content': {
    padding: '0.5rem 0',
  },
  '.cm-gutters': {
    cursor: 'default',
  },
});

function resolveViewerLanguage(language: string): CodeLanguage | null {
  const normalized = language.trim().toLowerCase();
  if (!normalized || normalized === 'text' || normalized === 'plaintext' || normalized === 'plain') {
    return null;
  }
  return languageForFence(normalized) ?? resolveLanguage('', normalized);
}

function incrementalChange(current: string, next: string): { from: number; to: number; insert: string } | null {
  if (current === next) return null;
  const minLength = Math.min(current.length, next.length);
  let start = 0;
  while (start < minLength && current.charCodeAt(start) === next.charCodeAt(start)) {
    start += 1;
  }
  let endCurrent = current.length;
  let endNext = next.length;
  while (
    endCurrent > start
    && endNext > start
    && current.charCodeAt(endCurrent - 1) === next.charCodeAt(endNext - 1)
  ) {
    endCurrent -= 1;
    endNext -= 1;
  }
  return {
    from: start,
    to: endCurrent,
    insert: next.slice(start, endNext),
  };
}

/**
 * Virtualized read-only source/text viewer backed by CodeMirror 6.
 * Lazily loads grammars through the shared `src/lib/code/languages.ts` registry
 * and reuses `--code-*` syntax tokens so every code surface shares one palette
 * and zero eager highlight.js grammars enter the bundle.
 */
export const TextViewer: FC<TextViewerProps> = ({ content, language = 'text' }) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const contentRef = useRef(content);
  const languageRef = useRef(language);
  contentRef.current = content;
  languageRef.current = language;

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const codeLanguage = resolveViewerLanguage(languageRef.current);
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: contentRef.current,
        extensions: [
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          EditorView.lineWrapping,
          lineNumbers(),
          sourceworkLinesPlugin,
          languageSlot(codeLanguage),
          codeHighlighting,
          findPanel(),
          viewerTheme,
          textViewerTheme,
          EditorView.contentAttributes.of({
            'aria-label': `Source text (${languageRef.current})`,
            tabindex: '0',
          }),
        ],
      }),
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useLayoutEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const nextDoc = view.state.toText(content);
    if (view.state.doc.eq(nextDoc)) return;
    const change = incrementalChange(view.state.doc.toString(), nextDoc.toString());
    if (change) {
      view.dispatch({ changes: change });
    }
  }, [content]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.contentDOM.setAttribute('aria-label', `Source text (${language})`);
    let active = true;
    fillLanguageSlot(view, resolveViewerLanguage(language), () => active && viewRef.current === view);
    return () => {
      active = false;
    };
  }, [language]);

  return (
    <div
      role="region"
      aria-label={`Text viewer (${language})`}
      data-language={language}
      className="overflow-hidden rounded-lg border border-border-subtle"
    >
      <div ref={hostRef} />
    </div>
  );
};
