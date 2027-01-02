import { useMemo } from 'react';

import { AlertCircle } from 'lucide-react';

import { Button } from '@/components/ui/primitives/button';
import { dateText, statusStyle } from '@/features/learning/practice/practical/practicalWorkbenchHelpers';
import { parseStderrDiagnostics, type CodeDiagnostic } from '@/features/learning/practice/practical/stderrDiagnostics';
import { CaseResults, type CaseResultView } from '@/features/learning/practice/shared/CaseResults';
import type { LearningPracticalRunDto } from '@/lib/bindings';

function viewStatus(status: string): CaseResultView['status'] {
  if (status === 'passed' || status === 'failed' || status === 'error' || status === 'timed_out') return status;
  if (status === 'not_run') return 'not_run';
  return 'ran';
}

function formatRunLatency(ms: number): string {
  if (ms < 1000) return `${Math.round(ms)}ms`;
  return `${(ms / 1000).toFixed(2).replace(/\.?0+$/, '')}s`;
}

export function RunOutput({
  output,
  cancelling,
  onCancel,
  onJumpToError,
}: {
  output: LearningPracticalRunDto;
  cancelling: boolean;
  onCancel: () => void;
  onJumpToError?: (diagnostic: CodeDiagnostic) => void;
}) {
  const cases: CaseResultView[] = useMemo(
    () => output.checks.map((check, index) => {
      const detail = check.detail ?? undefined;
      return {
        id: detail?.caseId ?? `check-${index}`,
        category: detail?.category ?? (check.name === 'Contained evaluator' ? 'Checks' : check.name),
        status: viewStatus(check.status),
        args: detail?.args ?? null,
        expected: detail?.expected ?? null,
        actual: detail?.actual ?? null,
        printed: detail?.printed || null,
        error: detail ? (detail.error ?? null) : check.message || null,
        elapsedMs: check.durationMs,
        hidden: detail?.visibility === 'hidden',
        mine: detail?.mine,
      };
    }),
    [output.checks],
  );

  const diagnostics = useMemo(() => parseStderrDiagnostics(output.stderr), [output.stderr]);

  const checkedCases = cases.filter((item) => item.status !== 'ran' && item.status !== 'not_run');
  const passedCount = checkedCases.filter((item) => item.status === 'passed').length;
  const totalLatencyMs = useMemo(() => {
    if (output.durationMs != null && output.durationMs > 0) return output.durationMs;
    const checkSum = output.checks.reduce((sum, check) => sum + (check.durationMs ?? 0), 0);
    if (checkSum > 0) return checkSum;
    if (output.completedAt && output.createdAt && output.completedAt > output.createdAt) {
      return output.completedAt - output.createdAt;
    }
    return null;
  }, [output.checks, output.completedAt, output.createdAt, output.durationMs]);

  return (
    <section
      aria-label="Run output"
      className="space-y-4 rounded-xl border border-border-subtle bg-surface p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <span className={`rounded-md px-2 py-0.5 text-xs font-semibold capitalize ${statusStyle(output.status)}`}>
            {output.status === 'interrupted' ? 'Interrupted · partial output' : output.status.replace('_', ' ')}
          </span>
          {(checkedCases.length > 0 || totalLatencyMs !== null) && (
            <span className="font-mono text-xs tabular-nums text-text-secondary">
              {checkedCases.length > 0 ? `Passed ${passedCount}/${checkedCases.length}` : ''}
              {checkedCases.length > 0 && totalLatencyMs !== null ? ' · ' : ''}
              {totalLatencyMs !== null ? formatRunLatency(totalLatencyMs) : ''}
            </span>
          )}
          <span className="text-xs text-text-muted">
            {dateText(output.createdAt)} · activity revision {output.activityRevision}
          </span>
        </div>
        {output.status === 'running' && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={cancelling}
            onClick={onCancel}
          >
            {cancelling ? 'Cancelling…' : 'Cancel run'}
          </Button>
        )}
      </div>

      {diagnostics.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5" aria-label="Detected error locations">
          {diagnostics.map((diag, index) => (
            <button
              key={`${diag.file ?? 'file'}:${diag.line}:${diag.column ?? 0}:${index}`}
              type="button"
              disabled={!onJumpToError}
              onClick={() => onJumpToError?.(diag)}
              className="inline-flex max-w-full items-center gap-1.5 rounded-md border border-danger/30 bg-danger-muted/35 px-2.5 py-1 text-left text-xs text-danger-fg transition-colors hover:bg-danger-muted/60 disabled:cursor-default disabled:hover:bg-danger-muted/35 focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            >
              <AlertCircle size={12} className="shrink-0" aria-hidden="true" />
              <span className="shrink-0 font-mono text-xxs font-semibold tabular-nums">
                {diag.file ? `${diag.file}:` : 'Line '}{diag.line}{diag.column ? `:${diag.column}` : ''}
              </span>
              <span className="truncate text-text-primary">{diag.message}</span>
            </button>
          ))}
        </div>
      )}

      <div className="grid gap-3 lg:grid-cols-2">
        <div>
          <h4 className="text-xs font-semibold uppercase tracking-[.14em] text-text-secondary">Output</h4>
          <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap wrap-break-word rounded-xl border border-border-subtle bg-surface-sunken p-3 font-mono text-xs leading-5 text-text-primary">
            {output.stdout || (output.status === 'running' ? 'Waiting for runtime output…' : 'No standard output.')}
          </pre>
        </div>
        <div>
          <h4 className="text-xs font-semibold uppercase tracking-[.14em] text-text-secondary">Errors</h4>
          <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap wrap-break-word rounded-xl border border-border-subtle bg-surface-sunken p-3 font-mono text-xs leading-5 text-text-primary">
            {output.stderr || 'No error output.'}
          </pre>
        </div>
      </div>

      {output.outputTruncated && (
        <p className="rounded-lg bg-warning-muted p-2 text-xs text-warning-fg">
          Output was truncated by the configured runtime limit.
        </p>
      )}

      {cases.length > 0 && <CaseResults cases={cases} title="Checks" />}
    </section>
  );
}
