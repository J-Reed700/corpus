import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';

import { MergeView } from '@codemirror/merge';
import { EditorState } from '@codemirror/state';
import { EditorView, lineNumbers } from '@codemirror/view';
import { FoldVertical, UnfoldVertical } from 'lucide-react';
import { createPortal } from 'react-dom';

import { Button } from '@/components/ui/primitives/button';
import { CodeViewer, type ExplorerLineRange } from '@/features/explorer';
import { eyebrow, sectionHeading } from '@/features/learning/drills/reveal/revealStyle';
import { FileTabs } from '@/features/learning/practice/shared/FileTabs';
import type { CodeReviewFileDto } from '@/lib/bindings';
import {
  codeFoldingExtension,
  codeHighlighting,
  fillLanguageSlot,
  findPanel,
  languageSlot,
  ligaturesExtension,
  resolveLanguage,
  viewerTheme,
} from '@/lib/code';
import { rangeHighlight, revealLines, setRangeHighlight } from '@/lib/code/rangeHighlight';

/** The lines an issue points at, in the code reviewed and, when they can be found, in the clean code. */
export interface ContrastFocus {
  path: string;
  label: string;
  reviewed: ExplorerLineRange;
  clean: ExplorerLineRange | null;
  nonce: number;
  /** The words of the source that settle the issue, for an explanation. */
  quote?: string | null;
}

const CONTRAST_HIGHLIGHT_CLASS = 'cm-explorer-highlight';

const contrastMergeTheme = EditorView.theme({
  '&': { height: '100%' },
  '.cm-scroller': { overflow: 'auto' },
  '.cm-explorer-highlight': { backgroundColor: 'color-mix(in oklch, var(--color-accent) 14%, transparent)' },
});

function FallbackCodePane({
  title,
  path,
  file,
  language,
  range,
  nonce,
}: {
  title: string;
  path: string;
  file: CodeReviewFileDto | undefined;
  language: string;
  range: ExplorerLineRange | null;
  nonce: number | null;
}) {
  const titleId = useId();
  const [picked, setPicked] = useState<ExplorerLineRange | null>(null);
  return (
    <div
      role="group"
      aria-labelledby={titleId}
      className="min-w-0 overflow-hidden rounded-2xl border border-border-default bg-bg"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 border-b border-border-default px-4 py-2">
        <h3 id={titleId} className={eyebrow}>
          {title}
        </h3>
        <span className="break-all font-mono text-xs text-text-muted">{path}</span>
      </div>
      <div className="h-[34rem] max-h-[75vh]">
        {file ? (
          <CodeViewer
            path={file.path}
            text={file.text}
            language={language}
            selection={picked}
            highlight={range}
            highlightNonce={nonce}
            onSelectLines={setPicked}
          />
        ) : (
          <p className="px-4 py-3 text-xs text-text-muted">This version has no {path}.</p>
        )}
      </div>
    </div>
  );
}

/**
 * Side-by-side `@codemirror/merge` (`MergeView`) contrast with word-level
 * inline diff highlighting, synced scroll, unchanged folding, and synchronized
 * focus line highlighting on both reviewed and clean panes.
 */
function MergeContrastView({
  path,
  language,
  reviewedFile,
  cleanFile,
  reviewedRange,
  cleanRange,
  nonce,
  foldUnchanged,
}: {
  path: string;
  language: string;
  reviewedFile: CodeReviewFileDto;
  cleanFile: CodeReviewFileDto;
  reviewedRange: ExplorerLineRange | null;
  cleanRange: ExplorerLineRange | null;
  nonce: number | null;
  foldUnchanged: boolean;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const mergeRef = useRef<MergeView | null>(null);
  const reviewedTitleId = useId();
  const cleanTitleId = useId();
  const [headerSlots, setHeaderSlots] = useState<{ left: HTMLDivElement; right: HTMLDivElement } | null>(null);

  // If the learner explicitly focused lines, avoid collapsing unchanged lines so
  // any highlighted line (even outside a changed hunk) stays mounted & visible.
  const shouldCollapse = foldUnchanged && !reviewedRange && !cleanRange;

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const resolvedLanguage = resolveLanguage(path, language);
    const shared = [
      viewerTheme,
      contrastMergeTheme,
      codeHighlighting,
      ligaturesExtension(true),
      languageSlot(resolvedLanguage),
      lineNumbers(),
      codeFoldingExtension(),
      findPanel(),
      rangeHighlight({ className: CONTRAST_HIGHLIGHT_CLASS }),
      EditorState.readOnly.of(true),
      EditorView.editable.of(false),
    ];

    const merge = new MergeView({
      parent: host,
      a: {
        doc: reviewedFile.text,
        extensions: [
          ...shared,
          EditorView.contentAttributes.of({ 'aria-label': `${path} reviewed`, tabindex: '0' }),
        ],
      },
      b: {
        doc: cleanFile.text,
        extensions: [
          ...shared,
          EditorView.contentAttributes.of({ 'aria-label': `${path} without issues`, tabindex: '0' }),
        ],
      },
      highlightChanges: true,
      gutter: true,
      ...(shouldCollapse ? { collapseUnchanged: { margin: 3, minSize: 4 } } : {}),
    });

    mergeRef.current = merge;

    // Attach accessible group semantics and header slots directly onto each
    // MergeView side so both panes remain queryable labeled groups.
    const leftPane = merge.a.dom.parentElement;
    const rightPane = merge.b.dom.parentElement;
    let leftSlot: HTMLDivElement | null = null;
    let rightSlot: HTMLDivElement | null = null;
    if (leftPane && rightPane) {
      leftPane.setAttribute('role', 'group');
      leftPane.setAttribute('aria-labelledby', reviewedTitleId);
      rightPane.setAttribute('role', 'group');
      rightPane.setAttribute('aria-labelledby', cleanTitleId);
      leftSlot = document.createElement('div');
      rightSlot = document.createElement('div');
      leftPane.prepend(leftSlot);
      rightPane.prepend(rightSlot);
      setHeaderSlots({ left: leftSlot, right: rightSlot });
    }

    let alive = true;
    fillLanguageSlot(merge.a, resolvedLanguage, () => alive && mergeRef.current === merge);
    fillLanguageSlot(merge.b, resolvedLanguage, () => alive && mergeRef.current === merge);

    return () => {
      alive = false;
      setHeaderSlots(null);
      leftSlot?.remove();
      rightSlot?.remove();
      merge.destroy();
      mergeRef.current = null;
    };
  }, [cleanFile.text, cleanTitleId, language, path, reviewedFile.text, reviewedTitleId, shouldCollapse]);

  useEffect(() => {
    const merge = mergeRef.current;
    if (!merge) return;
    merge.a.dispatch({ effects: setRangeHighlight.of(reviewedRange) });
    if (reviewedRange) revealLines(merge.a, reviewedRange);
    merge.b.dispatch({ effects: setRangeHighlight.of(cleanRange) });
    if (cleanRange) revealLines(merge.b, cleanRange);
  }, [cleanRange, nonce, reviewedRange, shouldCollapse]);

  return (
    <div className="studio-code-contrast overflow-hidden rounded-2xl border border-border-default bg-bg">
      <div ref={hostRef} className="studio-code-contrast__merge h-[34rem] max-h-[75vh] overflow-auto" />
      {headerSlots && (
        <>
          {createPortal(
            <div className="flex flex-wrap items-baseline justify-between gap-x-3 border-b border-border-default bg-surface px-4 py-2">
              <h3 id={reviewedTitleId} className={eyebrow}>
                The code you reviewed
              </h3>
              <span className="break-all font-mono text-xs text-text-muted">{path}</span>
            </div>,
            headerSlots.left,
          )}
          {createPortal(
            <div className="flex flex-wrap items-baseline justify-between gap-x-3 border-b border-border-default bg-surface px-4 py-2">
              <h3 id={cleanTitleId} className={eyebrow}>
                The code without the issues
              </h3>
              <span className="break-all font-mono text-xs text-text-muted">{path}</span>
            </div>,
            headerSlots.right,
          )}
        </>
      )}
    </div>
  );
}

/** The contrasting-cases step: the code the learner reviewed beside the same code without the issues. */
export function CodeContrast({
  language,
  reviewed,
  clean,
  paths,
  path,
  onPathChange,
  focus,
}: {
  language: string;
  reviewed: readonly CodeReviewFileDto[];
  clean: readonly CodeReviewFileDto[];
  paths: readonly string[];
  path: string;
  onPathChange: (path: string) => void;
  focus: ContrastFocus | null;
}) {
  const headingId = useId();
  const [foldUnchanged, setFoldUnchanged] = useState(true);
  const tabbed = paths.length > 1;
  const active = focus?.path === path ? focus : null;
  const cleanRange = active?.clean ?? null;
  const reviewedFile = reviewed.find((file) => file.path === path);
  const cleanFile = clean.find((file) => file.path === path);
  const bothPresent = Boolean(reviewedFile && cleanFile);

  return (
    <section aria-labelledby={headingId} className="space-y-3">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <h2 id={headingId} className={sectionHeading}>
            The code you reviewed · The code without the issues
          </h2>
          <p className="mt-1 text-xs text-text-secondary">
            Choose an issue’s lines above to see them here, in both versions.
          </p>
        </div>
        {bothPresent && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            aria-pressed={foldUnchanged}
            onClick={() => setFoldUnchanged((value) => !value)}
            className="gap-1.5"
          >
            {foldUnchanged ? <UnfoldVertical className="h-3.5 w-3.5" aria-hidden="true" /> : <FoldVertical className="h-3.5 w-3.5" aria-hidden="true" />}
            <span>{foldUnchanged ? 'Show all lines' : 'Fold unchanged'}</span>
          </Button>
        )}
      </div>

      {tabbed && (
        <FileTabs files={paths.map((p) => ({ path: p }))} active={path} onSelect={onPathChange} label="Files" />
      )}

      <div
        role={tabbed ? 'tabpanel' : undefined}
        aria-label={tabbed ? path : undefined}
      >
        {bothPresent && reviewedFile && cleanFile ? (
          <MergeContrastView
            key={path}
            path={path}
            language={language}
            reviewedFile={reviewedFile}
            cleanFile={cleanFile}
            reviewedRange={active?.reviewed ?? null}
            cleanRange={cleanRange}
            nonce={active?.nonce ?? null}
            foldUnchanged={foldUnchanged}
          />
        ) : (
          <div className="grid gap-4 lg:grid-cols-2">
            <FallbackCodePane
              key={`reviewed:${path}`}
              title="The code you reviewed"
              path={path}
              file={reviewedFile}
              language={language}
              range={active?.reviewed ?? null}
              nonce={active?.nonce ?? null}
            />
            <FallbackCodePane
              key={`clean:${path}`}
              title="The code without the issues"
              path={path}
              file={cleanFile}
              language={language}
              range={cleanRange}
              nonce={cleanRange ? (active?.nonce ?? null) : null}
            />
          </div>
        )}
      </div>
      <p role="status" className="sr-only">
        {active ? `Showing ${active.label}` : ''}
      </p>
    </section>
  );
}
