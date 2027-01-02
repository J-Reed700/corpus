import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { EditorSelection, Prec } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { AlertCircle, Search, WrapText } from 'lucide-react';

import {
  createStderrLintExtension,
  diagnosticsForFile,
  type CodeDiagnostic,
} from '@/features/learning/practice/practical/stderrDiagnostics';
import {
  CodeSurface,
  PLAIN_TEXT_LABEL,
  resolveLanguage,
  type CodeSurfaceHandle,
} from '@/lib/code';

import '@/features/learning/practice/practical/learningCodeEditor.css';

export interface LearningCodeEditorJumpTarget {
  line: number;
  column?: number | null;
  nonce: number;
}

export interface LearningCodeEditorProps {
  /** The active file path. Its name or extension selects the language. */
  path: string;
  /** The parent-owned file contents. */
  value: string;
  /** Receives edits made by the learner. */
  onChange: (value: string) => void;
  /** Prevents all document edits while preserving search and selection. */
  readOnly?: boolean;
  /** Accessible name for the code editing region. */
  ariaLabel?: string;
  /** Minimum editor height in pixels or CSS units. */
  minHeight?: number | string;
  /** Hides the component path label when a parent file tab already identifies the file. */
  showPath?: boolean;
  /** Runs when the learner presses Mod-Enter (Cmd-Enter on macOS). */
  onRunShortcut?: () => void;
  /** Optional parsed runtime/compiler diagnostics rendered via `@codemirror/lint` + error pills. */
  diagnostics?: readonly CodeDiagnostic[];
  /** Optional line/column jump trigger (increment `nonce` to re-jump). */
  jumpToLine?: LearningCodeEditorJumpTarget | null;
}

function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return false;
  const platform = (navigator.platform || '').toUpperCase();
  if (platform.includes('MAC')) return true;
  const userAgent = (navigator.userAgent || '').toUpperCase();
  return userAgent.includes('MACINTOSH') || userAgent.includes('MAC OS X');
}

function jumpViewToLocation(view: EditorView | null, lineNumber: number, column?: number | null) {
  if (!view) return;
  const { doc } = view.state;
  const safeLine = Math.min(Math.max(1, lineNumber), doc.lines);
  const line = doc.line(safeLine);
  const colOffset = column != null ? Math.min(Math.max(0, column - 1), line.length) : 0;
  const pos = line.from + colOffset;
  view.dispatch({
    selection: EditorSelection.cursor(pos),
    effects: EditorView.scrollIntoView(pos, { y: 'center' }),
  });
  view.focus();
}

/**
 * Sourcework's Learning Studio code editor built directly on the shared
 * `@/lib/code` `CodeSurface` (sharing `viewerTheme`, `codeHighlighting`,
 * `findPanel`, `gotoLinePanel`, and modular compartments with `CodeViewer`).
 */
export function LearningCodeEditor({
  path,
  value,
  onChange,
  readOnly = false,
  ariaLabel,
  minHeight = 300,
  showPath = true,
  onRunShortcut,
  diagnostics,
  jumpToLine,
}: LearningCodeEditorProps) {
  const surfaceRef = useRef<CodeSurfaceHandle>(null);
  const runShortcutRef = useRef(onRunShortcut);
  const [wrapping, setWrapping] = useState(false);

  // Sync callback ref inside layout effect (React 19 compiler-safe).
  useLayoutEffect(() => {
    runShortcutRef.current = onRunShortcut;
  }, [onRunShortcut]);

  const activeLanguage = resolveLanguage(path);

  const fileDiagnostics = useMemo(
    () => (diagnostics?.length ? diagnosticsForFile(diagnostics, path) : []),
    [diagnostics, path],
  );

  const lintExtension = useMemo(
    () => createStderrLintExtension(fileDiagnostics),
    [fileDiagnostics],
  );

  const hasRunShortcut = Boolean(onRunShortcut);
  const extraExtensions = useMemo(
    () => (hasRunShortcut
      ? [
        Prec.high(keymap.of([
          {
            key: 'Mod-Enter',
            run: () => {
              runShortcutRef.current?.();
              return true;
            },
          },
        ])),
      ]
      : undefined),
    [hasRunShortcut],
  );

  useEffect(() => {
    if (!jumpToLine) return;
    jumpViewToLocation(surfaceRef.current?.view ?? null, jumpToLine.line, jumpToLine.column);
  }, [jumpToLine]);

  const isMac = typeof window !== 'undefined' && isMacPlatform();
  const modLabel = isMac ? '⌘' : 'Ctrl+';

  return (
    <section
      className="learning-code-editor min-w-0 overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm"
      aria-label={`${path} editor`}
    >
      <header className="learning-code-editor__toolbar flex min-h-10 items-center justify-between gap-3 border-b border-border-subtle px-3 sm:px-4">
        <div className="flex min-w-0 items-center gap-2">
          <span className="learning-code-editor__dot" aria-hidden="true" />
          {showPath && (
            <span className="truncate font-mono text-xs text-text-secondary" title={path}>
              {path || 'Untitled'}
            </span>
          )}
          <span className="learning-code-editor__language shrink-0 rounded-full px-2 py-0.5 text-xxs font-semibold uppercase tracking-[.12em]">
            {activeLanguage?.label ?? PLAIN_TEXT_LABEL}
          </span>
          {readOnly && (
            <span className="learning-code-editor__readonly shrink-0 text-xxs font-semibold uppercase tracking-[.12em]">
              Read only
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            aria-pressed={wrapping}
            aria-label="Toggle word wrap"
            title={wrapping ? 'Disable word wrap' : 'Enable word wrap'}
            onClick={() => setWrapping((current) => !current)}
            className="learning-code-editor__control inline-flex h-7 items-center gap-1 rounded-lg px-2 text-xs font-medium transition-colors focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
          >
            <WrapText size={13} aria-hidden="true" />
            <span className="hidden md:inline">Wrap</span>
          </button>
          <button
            type="button"
            className="learning-code-editor__find inline-flex h-7 shrink-0 items-center gap-1.5 rounded-lg px-2 text-xs font-medium transition-colors focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            aria-label="Find in code"
            title={`Find in code (${modLabel}F)`}
            onClick={() => surfaceRef.current?.openFind()}
          >
            <Search size={13} aria-hidden="true" />
            <span className="hidden sm:inline">Find</span>
            <kbd className="hidden rounded border border-border-subtle px-1 py-0.5 font-mono text-xxs text-text-muted sm:inline">
              {modLabel}F
            </kbd>
          </button>
        </div>
      </header>

      {fileDiagnostics.length > 0 && (
        <div
          role="region"
          aria-label="Editor diagnostics"
          className="flex flex-wrap items-center gap-1.5 border-b border-border-subtle bg-danger-muted/35 px-3 py-1.5 sm:px-4"
        >
          {fileDiagnostics.map((diag, index) => (
            <button
              key={`${diag.line}:${diag.column ?? 0}:${index}`}
              type="button"
              onClick={() => jumpViewToLocation(surfaceRef.current?.view ?? null, diag.line, diag.column)}
              className="inline-flex max-w-full items-center gap-1.5 rounded-md border border-danger/30 bg-surface px-2 py-0.5 text-left text-xxs text-danger-fg transition-colors hover:bg-danger-muted/50 focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
              title={`Jump to line ${diag.line}${diag.column ? `, column ${diag.column}` : ''}`}
            >
              <AlertCircle size={11} className="shrink-0" aria-hidden="true" />
              <span className="shrink-0 font-mono font-semibold tabular-nums">
                L{diag.line}{diag.column ? `:${diag.column}` : ''}
              </span>
              <span className="truncate text-text-primary">{diag.message}</span>
            </button>
          ))}
        </div>
      )}

      <div
        className="learning-code-editor__body overflow-auto"
        style={{ minHeight: typeof minHeight === 'number' ? `${minHeight}px` : minHeight, maxHeight: '65vh' }}
      >
        <CodeSurface
          ref={surfaceRef}
          path={path}
          value={value}
          onChange={onChange}
          editable={!readOnly}
          wrapping={wrapping}
          folding
          find
          gotoLine
          lint={lintExtension}
          ariaLabel={ariaLabel}
          extensions={extraExtensions}
        />
      </div>
      <footer className="learning-code-editor__hint flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-border-subtle px-3 py-2 text-xs text-text-muted sm:px-4">
        <span>
          {readOnly
            ? 'Read-only file'
            : `Tab indents · ${modLabel}Z undo · ${modLabel}F find${onRunShortcut ? ` · ${modLabel}Enter run` : ''}`}
        </span>
        {!readOnly && <span>Press Esc, then Tab to move focus</span>}
      </footer>
    </section>
  );
}

export default LearningCodeEditor;
