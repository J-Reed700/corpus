import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';

import { ConfirmDialog } from '@/components/ConfirmDialog/ConfirmDialog';
import { Button } from '@/components/ui/primitives/button';
import type { ExplorerLineRange } from '@/features/explorer';
import { ElapsedClock } from '@/features/learning/practice/shared/ElapsedClock';
import type { CodeReviewSeverity } from '@/lib/bindings';
import { coveringModal } from '@/lib/dom/modalDialog';

import { DrillFailure } from './DrillFailure';
import { drillMeta, kindOf } from './drillMaterial';
import { describeSpan, lineCount, type DraftFinding } from './findings';
import { FindingsList } from './FindingsList';
import { MaterialPane } from './MaterialPane';
import { plural } from './reveal/revealCopy';
import { ReviewComposer } from './ReviewComposer';

import type { CodeReviewDrill } from './useCodeReviewDrill';

interface Picked {
  path: string;
  range: ExplorerLineRange;
}

function taskLine(passage: boolean, issues: number): string {
  const thing = passage ? 'error' : 'issue';
  const material = passage ? 'explanation' : 'code';
  if (issues === 1) return `Find the ${thing} in this ${material}, and say what is wrong and how to fix it.`;
  return `Find the ${plural(issues, thing)} in this ${material}, and say what is wrong and how to fix each.`;
}

/** The time the attempt has run, counted from when it started, against the limit the learner chose. */
function DrillClock({ startedAt, limitMs }: { startedAt: number; limitMs: number }) {
  const [elapsedMs] = useState(() => Math.max(0, Date.now() - startedAt));
  return <ElapsedClock elapsedMs={elapsedMs} running softLimitMs={limitMs} label="Time" />;
}

/**
 * The review: the drill's files on the left, to read and pick lines from, and on the right the comment being written,
 * the comments so far, the optional fix and the hand-in.
 */
export function DrillReview({ drill, back }: { drill: CodeReviewDrill; back: ReactNode }) {
  const { session, review, failure, retry } = drill;
  const [activePath, setActivePath] = useState(session?.drill.files[0]?.path ?? '');
  const [picked, setPicked] = useState<Picked | null>(null);
  const [highlight, setHighlight] = useState<{ path: string; range: ExplorerLineRange; nonce: number } | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [activeFindingId, setActiveFindingId] = useState<string | null>(null);
  const [writingFix, setWritingFix] = useState(false);
  const [confirmEmpty, setConfirmEmpty] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const composerRef = useRef<HTMLTextAreaElement>(null);

  const show = (finding: DraftFinding) => {
    const { span } = finding;
    if (!span) return;
    setWritingFix(false);
    setActivePath(span.path);
    setHighlight((previous) => ({
      path: span.path,
      range: { startLine: span.start, endLine: span.end },
      nonce: (previous?.nonce ?? 0) + 1,
    }));
  };

  const handIn = () => {
    if (review.findings.length === 0) setConfirmEmpty(true);
    else review.submit();
  };

  const showFindingRef = useRef(show);
  const handInRef = useRef(handIn);
  useLayoutEffect(() => {
    showFindingRef.current = show;
    handInRef.current = handIn;
  });

  useEffect(() => {
    if (!session) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || confirmEmpty) return;
      if (coveringModal(rootRef.current)) return;
      const target = event.target instanceof Element ? event.target : null;
      const typing = Boolean(target?.closest('textarea, select, [contenteditable="true"], .cm-editor, input:not([type="checkbox"]):not([type="radio"]):not([type="button"])'));

      // Cmd/Ctrl+Enter outside the comment textarea submits the drill review.
      if (event.key === 'Enter' && (event.metaKey || event.ctrlKey) && !typing) {
        event.preventDefault();
        handInRef.current();
        return;
      }
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return;

      const lower = event.key.toLowerCase();
      if (lower === 'c') {
        event.preventDefault();
        composerRef.current?.focus();
        return;
      }
      if (lower === 'j' || lower === 'k') {
        const list = review.findings;
        if (list.length === 0) return;
        event.preventDefault();
        const currentIndex = activeFindingId ? list.findIndex((item) => item.id === activeFindingId) : -1;
        const delta = lower === 'j' ? 1 : -1;
        const nextIndex = currentIndex === -1
          ? (delta > 0 ? 0 : list.length - 1)
          : Math.max(0, Math.min(list.length - 1, currentIndex + delta));
        const nextFinding = list[nextIndex];
        if (nextFinding) {
          setActiveFindingId(nextFinding.id);
          showFindingRef.current(nextFinding);
          const node = rootRef.current?.querySelector<HTMLElement>(`[data-finding-id="${nextFinding.id}"]`);
          node?.scrollIntoView?.({ block: 'nearest' });
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeFindingId, confirmEmpty, review.findings, session]);

  if (!session) return null;
  const { files } = session.drill;
  const kind = kindOf(session.drill);
  const passage = kind === 'passage';
  const active = files.find((file) => file.path === activePath) ?? files[0];
  const editing = review.findings.find((finding) => finding.id === editingId) ?? null;
  const spanOfPicked = picked
    ? { path: picked.path, start: picked.range.startLine, end: picked.range.endLine }
    : null;

  const selectLines = (range: ExplorerLineRange | null) => {
    if (!range) {
      setPicked(null);
      return;
    }
    const last = lineCount(active.text);
    if (range.startLine > last) return;
    setPicked({ path: active.path, range: { startLine: range.startLine, endLine: Math.min(range.endLine, last) } });
  };

  const finish = () => {
    setEditingId(null);
    setPicked(null);
  };

  const save = (input: { text: string; severity: CodeReviewSeverity | null }) => {
    if (editing) review.update(editing.id, { span: spanOfPicked, ...input });
    else review.add({ span: spanOfPicked, ...input });
    finish();
  };

  const edit = (finding: DraftFinding) => {
    setEditingId(finding.id);
    const { span } = finding;
    setPicked(span ? { path: span.path, range: { startLine: span.start, endLine: span.end } } : null);
    if (span) {
      setWritingFix(false);
      setActivePath(span.path);
    }
  };

  const remove = (finding: DraftFinding) => {
    if (finding.id === editingId) finish();
    review.remove(finding.id);
  };

  const changed = review.changedPaths.length;

  return (
    <div ref={rootRef} className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b border-border-subtle px-4 py-2.5 sm:px-5">
        <div className="min-w-0">
          <h2 className="truncate font-sans text-base font-semibold tracking-tight text-text-primary">{session.drill.title}</h2>
          <p className="text-xs text-text-muted">{drillMeta(session.drill, session.mode)}</p>
        </div>
        <div className="ml-auto flex flex-wrap items-center gap-2.5">
          {session.limitMs !== null && (
            <DrillClock startedAt={session.startedAt} limitMs={session.limitMs} />
          )}
          {back}
        </div>
      </header>

      <p className="border-b border-border-subtle bg-surface-sunken px-4 py-2 text-xs font-medium text-text-secondary sm:px-5">
        {taskLine(passage, session.drill.issues)}
      </p>

      <div className="grid min-h-0 flex-1 gap-4 overflow-y-auto p-4 sm:p-5 lg:grid-cols-[minmax(0,1fr)_minmax(22rem,28rem)] lg:grid-rows-[minmax(0,1fr)] lg:overflow-hidden">
        <div className="h-[32rem] min-h-0 lg:h-full">
          <MaterialPane
            drill={session.drill}
            activePath={active.path}
            onActivePath={setActivePath}
            writingFix={writingFix}
            selection={picked?.path === active.path ? picked.range : null}
            onSelectLines={selectLines}
            highlight={highlight?.path === active.path ? highlight.range : null}
            highlightNonce={highlight?.path === active.path ? highlight.nonce : null}
            fixEdits={review.fixEdits}
            onFixEdit={review.editFix}
          />
        </div>

        <div className="flex min-h-0 flex-col gap-3.5 lg:overflow-y-auto lg:pr-1">
          <ReviewComposer
            key={editing?.id ?? 'new'}
            inputRef={composerRef}
            material={kind}
            selection={spanOfPicked ? describeSpan(spanOfPicked, kind) : null}
            onClearSelection={() => setPicked(null)}
            editing={editing}
            onSave={save}
            onCancel={finish}
          />

          <FindingsList
            findings={review.findings}
            material={kind}
            editingId={editingId}
            activeId={activeFindingId}
            onShow={(finding) => {
              setActiveFindingId(finding.id);
              show(finding);
            }}
            onEdit={edit}
            onRemove={remove}
            onMove={(finding, delta) => review.move(finding.id, delta)}
          />

          <section aria-labelledby="drill-fix-title" className="rounded-xl border border-border-subtle bg-surface p-3.5">
            <h3 id="drill-fix-title" className="text-xs font-semibold text-text-primary">Your fix</h3>
            <p className="mt-1 text-xs leading-5 text-text-secondary">
              {passage
                ? 'Optional. Rewrite what you think is wrong in your own copy of the explanation, one sentence to a line.'
                : 'Optional. Edit your own copy of the files; only the files you change are handed in.'}
            </p>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <Button type="button" variant="outline" size="sm" aria-expanded={writingFix} onClick={() => setWritingFix((open) => !open)}>
                {writingFix ? (passage ? 'Back to the explanation' : 'Back to the code') : 'Write a fix (optional)'}
              </Button>
              {changed > 0 && (
                <>
                  <span className="text-xs text-text-secondary">
                    {passage ? 'Explanation changed' : changed === 1 ? '1 file changed' : `${changed} files changed`}
                  </span>
                  <Button type="button" variant="ghost" size="sm" onClick={review.discardFix}>Discard my changes</Button>
                </>
              )}
            </div>
          </section>

          <div className="sticky bottom-0 mt-auto space-y-2.5 border-t border-border-subtle bg-surface pb-1 pt-3">
            {failure && <DrillFailure failure={failure} onRetry={retry} />}
            <Button type="button" className="w-full" disabled={review.submitting} onClick={handIn} aria-label={review.submitting ? 'Submitting…' : 'Submit review'}>
              <span>{review.submitting ? 'Submitting…' : 'Submit review'}</span>
              {!review.submitting && <kbd aria-hidden="true" className="ml-1.5 rounded border border-current/20 px-1 font-mono text-xxs opacity-70">⌘↵</kbd>}
            </Button>
          </div>
        </div>
      </div>

      <ConfirmDialog
        isOpen={confirmEmpty}
        title="Submit with no comments?"
        message={passage
          ? 'You have not left a comment. A review with none finds none of the errors.'
          : 'You have not left a comment. A review with none finds none of the issues.'}
        confirmLabel="Submit anyway"
        cancelLabel="Keep reviewing"
        onConfirm={() => review.submit()}
        onCancel={() => setConfirmEmpty(false)}
      />
    </div>
  );
}
