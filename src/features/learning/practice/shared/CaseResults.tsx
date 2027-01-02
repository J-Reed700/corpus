import { Fragment } from 'react';

import { AlertCircle, CheckCircle2, CircleDashed, EyeOff, Play, Timer, XCircle } from 'lucide-react';

export interface CaseResultView {
  id: string;
  category: string;
  status: 'passed' | 'failed' | 'error' | 'ran' | 'timed_out' | 'not_run';
  args?: string[] | null;
  expected?: string | null;
  actual?: string | null;
  printed?: string | null;
  error?: string | null;
  elapsedMs?: number | null;
  hidden?: boolean;
  mine?: boolean;
}

const FAILING = new Set<CaseResultView['status']>(['failed', 'error', 'timed_out']);
const REST: CaseResultView['status'][] = ['not_run', 'ran', 'passed'];
const rank = (status: CaseResultView['status']) => (FAILING.has(status) ? -1 : REST.indexOf(status));

export function caseSummary(cases: CaseResultView[]): string {
  if (cases.length === 0) return '';
  const checked = cases.filter((c) => c.status !== 'ran');
  if (checked.length === 0) return `Ran ${cases.length} ${cases.length === 1 ? 'input' : 'inputs'}.`;
  const passed = checked.filter((c) => c.status === 'passed').length;
  const failing = checked.filter((c) => FAILING.has(c.status));
  const base = `${passed} of ${checked.length} passed`;
  return failing.length > 0 ? `${base}. Failing: ${failing.map((c) => c.category).join(', ')}` : base;
}

const STATUS: Record<CaseResultView['status'], { text: string; Icon: typeof XCircle; tone: string }> = {
  passed: { text: 'Passed', Icon: CheckCircle2, tone: 'text-success-fg' },
  failed: { text: 'Failed', Icon: XCircle, tone: 'text-danger-fg' },
  error: { text: 'Error', Icon: AlertCircle, tone: 'text-danger-fg' },
  timed_out: { text: 'Timed out', Icon: Timer, tone: 'text-warning-fg' },
  ran: { text: 'Ran', Icon: Play, tone: 'text-text-secondary' },
  not_run: { text: 'Not run', Icon: CircleDashed, tone: 'text-text-secondary' },
};

interface DiffSegment {
  text: string;
  changed: boolean;
}

/**
 * Computes crisp inline token/character diff spans between `expected` and `actual`
 * so failing check outputs highlight the exact divergence while keeping the
 * full string intact inside `<code>`.
 */
function diffPair(expected: string, actual: string): { expected: DiffSegment[]; actual: DiffSegment[] } {
  if (expected === actual) {
    return {
      expected: [{ text: expected, changed: false }],
      actual: [{ text: actual, changed: false }],
    };
  }
  // Tokenize into words, numbers, punctuation, or whitespace for readable inline diffs;
  // fall back to character slicing on single-token mismatches.
  const tokenize = (value: string) => value.match(/\w+|\s+|[^\w\s]/g) ?? [value];
  const a = tokenize(expected);
  const b = tokenize(actual);

  // If huge outputs (e.g. > 400 tokens), use fast common prefix + suffix slicing to stay O(N).
  if (a.length * b.length > 160_000) {
    let prefix = 0;
    const minLen = Math.min(expected.length, actual.length);
    while (prefix < minLen && expected[prefix] === actual[prefix]) prefix += 1;
    let suffix = 0;
    while (
      suffix < minLen - prefix
      && expected[expected.length - 1 - suffix] === actual[actual.length - 1 - suffix]
    ) {
      suffix += 1;
    }
    const build = (str: string): DiffSegment[] => {
      const segs: DiffSegment[] = [];
      if (prefix > 0) segs.push({ text: str.slice(0, prefix), changed: false });
      const mid = str.slice(prefix, str.length - suffix);
      if (mid) segs.push({ text: mid, changed: true });
      if (suffix > 0) segs.push({ text: str.slice(str.length - suffix), changed: false });
      return segs;
    };
    return { expected: build(expected), actual: build(actual) };
  }

  // LCS table over tokens.
  const m = a.length;
  const n = b.length;
  const dp: Uint16Array[] = Array.from({ length: m + 1 }, () => new Uint16Array(n + 1));
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }

  const expOut: DiffSegment[] = [];
  const actOut: DiffSegment[] = [];
  const push = (list: DiffSegment[], text: string, changed: boolean) => {
    const prev = list[list.length - 1];
    if (prev?.changed === changed) prev.text += text;
    else list.push({ text, changed });
  };

  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      push(expOut, a[i], false);
      push(actOut, b[j], false);
      i += 1;
      j += 1;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      push(expOut, a[i], true);
      i += 1;
    } else {
      push(actOut, b[j], true);
      j += 1;
    }
  }
  while (i < m) {
    push(expOut, a[i], true);
    i += 1;
  }
  while (j < n) {
    push(actOut, b[j], true);
    j += 1;
  }

  return { expected: expOut, actual: actOut };
}

function Detail({
  name,
  value,
  segments,
  diffTone,
}: {
  name: string;
  value: string;
  segments?: DiffSegment[];
  diffTone?: 'expected' | 'actual';
}) {
  const markClass = diffTone === 'expected'
    ? 'rounded-xs bg-success-muted px-0.5 text-success-fg'
    : 'rounded-xs bg-danger-muted px-0.5 text-danger-fg';
  return (
    <div className="space-y-0.5">
      <dt className="text-xs font-medium text-text-secondary">{name}</dt>
      <dd>
        <code className="block whitespace-pre-wrap break-words rounded-md bg-surface-sunken px-2 py-1 font-mono text-xs text-text-primary">
          {segments
            ? segments.map((seg, index) => (
              seg.changed
                ? <mark key={index} className={markClass}>{seg.text}</mark>
                : <Fragment key={index}>{seg.text}</Fragment>
            ))
            : value}
        </code>
      </dd>
    </div>
  );
}

function Row({ item }: { item: CaseResultView }) {
  const { text, Icon, tone } = STATUS[item.status];
  const input = item.args?.join(', ');
  const diff = item.expected && item.actual && item.expected !== item.actual
    ? diffPair(item.expected, item.actual)
    : null;
  return (
    <li data-case-id={item.id} className="rounded-xl border border-border-subtle bg-surface-sunken p-3">
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className={`inline-flex items-center gap-1.5 font-medium ${tone}`}>
          <Icon size={14} className="shrink-0" aria-hidden="true" />
          {text}
        </span>
        <span className="text-sm text-text-primary">{item.category}</span>
        {item.mine && <span className="rounded-full bg-accent-muted px-2 py-0.5 font-medium text-accent">Yours</span>}
        {item.elapsedMs !== null && item.elapsedMs !== undefined && (
          <span className="ml-auto tabular-nums text-text-muted">{item.elapsedMs} ms</span>
        )}
      </div>
      {item.hidden ? (
        <p className="mt-2 flex items-center gap-1.5 text-xs text-text-secondary">
          <EyeOff size={13} aria-hidden="true" />
          The input and expected output are kept back.
        </p>
      ) : (
        <dl className="mt-2 space-y-2">
          {input ? <Detail name="Input" value={input} /> : null}
          {item.expected ? <Detail name="Expected" value={item.expected} segments={diff?.expected} diffTone="expected" /> : null}
          {item.actual ? <Detail name="Got" value={item.actual} segments={diff?.actual} diffTone="actual" /> : null}
          {item.printed ? <Detail name="Printed" value={item.printed} /> : null}
          {item.error ? <Detail name="Error" value={item.error} /> : null}
        </dl>
      )}
    </li>
  );
}

/** Per-case results: a spoken summary, failures first, details in code. */
export function CaseResults({
  cases,
  title = 'Checks',
  emptyText = 'No results yet.',
}: {
  cases: CaseResultView[];
  title?: string;
  emptyText?: string;
}) {
  const sorted = [...cases].sort((a, b) => rank(a.status) - rank(b.status));
  return (
    <section className="space-y-3">
      <h3 className="text-sm font-semibold text-text-primary">{title}</h3>
      {cases.length === 0 ? (
        <p className="text-xs text-text-secondary">{emptyText}</p>
      ) : (
        <>
          <p role="status" className="text-xs text-text-secondary">
            {caseSummary(cases)}
          </p>
          <ul className="space-y-2">
            {sorted.map((item) => (
              <Row key={item.id} item={item} />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
