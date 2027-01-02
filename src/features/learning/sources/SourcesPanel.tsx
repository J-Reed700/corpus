import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { BookOpen, Check, ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight, Clock3, FileText, Globe2, Plus, RefreshCw, Search, ShieldAlert } from 'lucide-react';

import { progressLine, recheckLine } from '@/features/learning/lessons/review/claimReviewCopy';
import { addedByLabel } from '@/features/learning/lessons/review/claimReviewPresentation';
import { AddSourceModal } from '@/features/learning/sources/AddSourceModal';
import { SavedSourcePreview } from '@/features/learning/sources/SavedSourcePreview';
import { SourceCleanup } from '@/features/learning/sources/SourceCleanup';
import { SourceTrustSection } from '@/features/learning/sources/trust/SourceTrustSection';
import { TrustLevelChip } from '@/features/learning/sources/trust/TrustBadge';
import { LEVEL_WORD, TRUST_LEVELS } from '@/features/learning/sources/trust/trustPresentation';
import { useSourceTrust } from '@/features/learning/sources/trust/useSourceTrust';
import {
  useLearningSourceVersion,
  useLearningSourceWorkspace,
} from '@/features/learning/sources/useLearningSources';
import { useSavedSourceReader } from '@/features/learning/sources/useSavedSourceReader';
import {
  isLegacySource,
  SOURCE_PAGE_SIZES,
  useSourceListState,
} from '@/features/learning/sources/useSourceListState';
import {
  type SourceRetryOperation,
  useSourceProgramOperations,
} from '@/features/learning/sources/useSourceOperations';
import { useReaderClosesWithOwner } from '@/features/reading';
import type {
  LearningSourceLibraryItemDto,
  LearningSourcePolicy,
  LearningTrustLevel,
} from '@/lib/bindings';
import { newId } from '@/lib/contracts/apiResult';

export { SOURCE_PAGE_SIZE_KEY, SOURCE_PAGE_SIZES } from '@/features/learning/sources/useSourceListState';

const EMPTY_SOURCES: LearningSourceLibraryItemDto[] = [];
const PAGER_BUTTON = 'grid h-6 w-6 shrink-0 place-items-center rounded-md border border-border-default bg-surface text-text-muted transition-colors hover:border-border-strong hover:text-text-primary disabled:opacity-40 disabled:hover:text-text-muted';

function date(value: number) { const parsed = new Date(value); return Number.isNaN(parsed.getTime()) ? 'Date unavailable' : parsed.toLocaleString(); }
function sourceTitle(source: LearningSourceLibraryItemDto) { return source.activeVersion?.title ?? source.pendingVersion?.title ?? source.requestedUrl ?? (source.kind === 'document' ? 'Library document' : 'Untitled source'); }
function statusLabel(source: LearningSourceLibraryItemDto) {
  if (source.pendingVersionId) return 'Update available';
  if (source.latestCheck?.status === 'failed') return 'Check failed';
  if (isLegacySource(source)) return 'Incomplete capture';
  if (source.freshnessPolicy === 'fixed') return 'Pinned snapshot';
  if (source.activeVersion) return 'Stored for offline reading';
  return 'No saved version';
}
function prettyPolicy(policy: LearningSourcePolicy) { return policy === 'before_use' ? 'Before use' : policy === 'fixed' ? 'Fixed snapshot' : 'Manual checks'; }

export function SourcesPanel({ programId, active = true, onOpenReview }: {
  programId: string;
  active?: boolean;
  /** Opens the review of the course's held lessons, after a new source re-checked their claims. */
  onOpenReview?: () => void;
}) {
  const workspace = useLearningSourceWorkspace(programId);
  const {
    busy: mutationBusy,
    checkWaiting,
    recheckProgress,
    recheck,
    error: runError,
    conflict: runConflict,
    retryKind,
    retryItem,
    dismissed,
    setCheckWaiting,
    setDismissed,
    runOperation,
    retryOperation: retryStoredOperation,
  } = useSourceProgramOperations(programId);

  const [selectedId, setSelectedId] = useState('');
  const [selectedVersionId, setSelectedVersionId] = useState('');
  const [addOpen, setAddOpen] = useState(false);
  const reader = useSavedSourceReader(programId);
  const readerOwner = `sources:${programId}`;
  useReaderClosesWithOwner(readerOwner);

  const lastItemRef = useRef<SourceRetryOperation | null>(retryItem);
  useLayoutEffect(() => {
    if (retryItem) lastItemRef.current = retryItem;
  }, [retryItem]);

  const operationMessage = dismissed ? '' : (runError ?? '');
  const reloadRequired = !dismissed && runConflict;
  const retryOperation = operationMessage && retryItem ? { kind: retryKind ?? '' } : null;
  const addTriggerRef = useRef<HTMLButtonElement>(null);

  const sources = useMemo(() => workspace.data?.sources ?? EMPTY_SOURCES, [workspace.data?.sources]);

  useEffect(() => {
    if (!sources.length) { setSelectedId(''); setSelectedVersionId(''); return; }
    if (!sources.some((item) => item.id === selectedId)) {
      const first = sources[0];
      setSelectedId(first.id);
      setSelectedVersionId(first.activeVersionId ?? first.pendingVersionId ?? '');
    }
  }, [sources, selectedId]);

  const selected = sources.find((source) => source.id === selectedId) ?? null;
  const selectedVersion = selected?.versions.find((item) => item.id === selectedVersionId) ?? null;
  const detailRequest = active && selected && selectedVersionId ? { programId, sourceId: selected.id, versionId: selectedVersionId } : null;
  const detail = useLearningSourceVersion(detailRequest);
  // Levels as the gate reads them, from judgements already made (§19).
  const trust = useSourceTrust(active ? { programId, sourceIds: [], claim: null, includeImpact: false } : null);
  const trustBySource = useMemo(() => new Map((trust.data?.sources ?? []).map((entry) => [entry.sourceId, entry])), [trust.data]);

  const {
    filter,
    setFilter,
    levelFilter,
    setLevelFilter,
    query,
    searchText,
    setSearchText,
    search,
    visibleSources,
    pageSources,
    page,
    pageCount,
    pageStart,
    pageSize,
    goToPage,
    changePageSize,
    counts,
  } = useSourceListState({ programId, sources, trustBySource });

  const titleOfVersion = (versionId: string) => {
    const owner = sources.find((source) => source.versions.some((version) => version.id === versionId));
    return owner?.versions.find((version) => version.id === versionId)?.title ?? (owner ? sourceTitle(owner) : null);
  };

  const perform = async (
    candidate: SourceRetryOperation,
    options: { closeOnSuccess?: boolean } = {},
  ) => {
    const { closeOnSuccess = true } = options;
    const previous = lastItemRef.current;
    const item: SourceRetryOperation =
      previous?.kind === candidate.kind && previous.fingerprint === candidate.fingerprint
        ? previous
        : candidate;
    lastItemRef.current = item;
    const ok = await runOperation(item);
    if (ok) {
      lastItemRef.current = null;
      if (closeOnSuccess && item.kind.startsWith('add-')) setAddOpen(false);
    }
    return ok;
  };

  const openSource = (sourceId: string, versionId?: string) => {
    const item = sources.find((entry) => entry.id === sourceId);
    if (!item) return;
    setSelectedId(sourceId);
    setSelectedVersionId(versionId ?? item.activeVersionId ?? item.pendingVersionId ?? '');
    // Opened from a search match: turn the list to the page that holds it.
    const index = visibleSources.findIndex((entry) => entry.id === sourceId);
    if (index >= 0) goToPage(Math.floor(index / pageSize) + 1);
  };

  /** Reads the version the detail pane shows in the docked reader, for itself rather than as a citation. */
  const openInReader = () => {
    const sourceId = selected?.id;
    const versionId = detail.data?.version.id;
    if (!sourceId || !versionId) return;
    void reader.open(readerOwner, [{ sourceId, versionId }], { citing: false });
  };

  const runRefresh = async (source: LearningSourceLibraryItemDto) => {
    const input = { programId, sourceId: source.id, expectedRevision: source.revision };
    await perform({
      kind: 'refresh',
      fingerprint: JSON.stringify(input),
      request: { ...input, operationId: newId() },
    });
  };
  const runAdopt = async (source: LearningSourceLibraryItemDto) => {
    if (!source.pendingVersionId) return;
    const input = { programId, sourceId: source.id, versionId: source.pendingVersionId, expectedRevision: source.revision };
    const ok = await perform({
      kind: 'adopt',
      fingerprint: JSON.stringify(input),
      request: { ...input, operationId: newId() },
    });
    if (ok) setSelectedVersionId(source.pendingVersionId);
  };
  const runPolicy = async (source: LearningSourceLibraryItemDto, policy: LearningSourcePolicy) => {
    const input = { programId, sourceId: source.id, freshnessPolicy: policy, expectedRevision: source.revision };
    await perform({
      kind: 'policy',
      fingerprint: JSON.stringify(input),
      request: { ...input, operationId: newId() },
    });
  };

  if (workspace.isLoading) return <div role="status" className="rounded-xl border border-border-subtle bg-surface p-8 text-sm text-text-muted">Opening the source library…</div>;
  if (workspace.error) return <section className="rounded-xl border border-border-subtle bg-surface p-6"><h3 className="font-sans text-lg font-semibold tracking-tight text-text-primary">The source library could not be opened</h3><p role="alert" className="mt-2 text-sm text-danger-fg">{workspace.error.message}</p><button type="button" onClick={() => void workspace.refetch()} className="mt-4 inline-flex h-8 items-center rounded-lg border border-border-default bg-surface px-3.5 text-xs font-medium text-text-primary transition-colors hover:border-border-strong hover:bg-surface-raised">Retry</button></section>;

  return <div className="min-w-0" data-testid="learning-sources-workspace">
    <header className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border-subtle bg-surface px-4 py-3.5 sm:px-5">
      <div className="min-w-0">
        <div className="flex flex-wrap items-baseline gap-x-2.5 gap-y-1">
          <h2 className="font-sans text-lg font-semibold tracking-tight text-text-primary sm:text-xl">Sources</h2>
          <span className="text-xs tabular-nums text-text-muted">
            {counts.downloaded} downloaded · {counts.pinned} pinned
          </span>
          {counts.updates > 0 && (
            <span className="rounded-full bg-warning-muted px-2 py-0.5 text-xxs font-medium tabular-nums text-warning-fg">
              {counts.updates} update{counts.updates === 1 ? '' : 's'}
            </span>
          )}
          {counts.failed > 0 && (
            <span className="rounded-full bg-danger-muted px-2 py-0.5 text-xxs font-medium tabular-nums text-danger-fg">
              {counts.failed} failed check{counts.failed === 1 ? '' : 's'}
            </span>
          )}
          {counts.legacy > 0 && (
            <span className="rounded-full border border-border-subtle bg-surface-sunken px-2 py-0.5 text-xxs tabular-nums text-text-muted">
              {counts.legacy} bounded capture{counts.legacy === 1 ? '' : 's'}
            </span>
          )}
        </div>
        <p className="mt-1 max-w-2xl text-xs leading-5 text-text-secondary">Reference collection used to write and check your lessons. Saved versions remain available for offline reading.</p>
      </div>
      <button ref={addTriggerRef} type="button" disabled={mutationBusy} onClick={() => { setDismissed(true); setAddOpen(true); }} className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover disabled:opacity-50"><Plus size={14} /> Add material</button>
    </header>

    {!addOpen && mutationBusy && <p role="status" className="mb-4 rounded-xl border border-border-subtle bg-surface px-4 py-3 text-sm text-text-secondary">{recheckProgress ? progressLine(recheckProgress) : 'Saving source…'}</p>}
    {recheckLine(recheck) && <p role="status" className="mb-4 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border border-border-subtle bg-surface px-4 py-3 text-sm text-text-primary">
      <span>{recheckLine(recheck)}</span>
      {onOpenReview && <button type="button" onClick={onOpenReview} className="font-medium text-accent underline underline-offset-2">Open the review</button>}
    </p>}

    <SourceCleanup programId={programId} notSources={workspace.data?.notSources ?? []} unusedResearch={workspace.data?.unusedResearch ?? []} />

    {(operationMessage || reloadRequired) && <div role="alert" className="mb-4 rounded-xl border border-danger/30 bg-danger-muted p-4 text-sm text-danger-fg"><p>{reloadRequired ? 'This source changed elsewhere. Reload the latest version before trying again.' : operationMessage}</p><div className="mt-3 flex flex-wrap gap-2">{retryOperation && !reloadRequired && <button type="button" onClick={() => void retryStoredOperation()} className="inline-flex h-8 items-center rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action hover:bg-action-hover">Try again</button>}{reloadRequired && <button type="button" disabled={workspace.isFetching} onClick={() => { void workspace.refetch().then((result) => { if (!result.isError) setDismissed(true); }); }} className="inline-flex h-8 items-center rounded-lg border border-danger/40 bg-surface px-3.5 text-xs font-medium text-danger-fg hover:bg-surface-raised disabled:opacity-50">Reload sources</button>}</div></div>}

    <div className="grid min-w-0 gap-4 lg:grid-cols-[minmax(230px,0.36fr)_minmax(0,1fr)]">
      <aside className="min-w-0 rounded-xl border border-border-subtle bg-surface p-4">
        <div className="flex flex-wrap items-center justify-between gap-2"><h3 className="font-sans text-sm font-semibold tracking-tight text-text-primary">Library</h3><span className="text-xs tabular-nums text-text-muted">{sources.length} {sources.length === 1 ? 'source' : 'sources'}</span></div>
        <label className="mt-3 flex h-8 items-center gap-2 rounded-lg border border-border-default bg-surface-sunken/50 px-2.5 transition-colors focus-within:border-accent focus-within:ring-2 focus-within:ring-ring"><Search size={14} className="shrink-0 text-text-muted" /><input aria-label="Search saved source text" value={searchText} onChange={(event) => setSearchText(event.target.value)} placeholder="Search saved text" className="min-w-0 flex-1 bg-transparent text-xs text-text-primary outline-hidden placeholder:text-text-muted" /></label>
        {query && <p className="mt-1.5 text-xxs text-text-muted">Searching saved versions only · never opens the web</p>}
        <div className="mt-2.5 space-y-2" aria-label="Source filters">
          <div className="grid grid-cols-4 gap-0.5 rounded-lg border border-border-subtle bg-surface-sunken p-0.5">
            {([['all', 'All'], ['updates', 'Updates'], ['pinned', 'Pinned'], ['attention', 'Attention']] as const).map(([value, label]) => (
              <button key={value} type="button" aria-pressed={filter === value} onClick={() => setFilter(value)} className={`h-6 truncate rounded-md px-1.5 text-xxs font-medium transition-colors ${filter === value ? 'bg-surface text-text-primary shadow-2xs' : 'text-text-muted hover:text-text-primary'}`}>{label}</button>
            ))}
          </div>
          <label className="flex items-center justify-between gap-2 text-xxs text-text-muted">
            <span>Trust level</span>
            <select aria-label="Filter by trust level" value={levelFilter} onChange={(event) => setLevelFilter(event.target.value as LearningTrustLevel | 'any')} className="h-7 min-w-0 rounded-md border border-border-default bg-surface pl-2 pr-7 text-xxs text-text-primary">
              <option value="any">Any</option>
              {TRUST_LEVELS.map((level) => <option key={level} value={level}>{LEVEL_WORD[level]}</option>)}
            </select>
          </label>
        </div>
        {query && search.isLoading && <p role="status" className="mt-3 text-xs text-text-muted">Searching saved text…</p>}
        {query && search.error && <div className="mt-3 rounded-lg border border-danger/25 bg-danger-muted p-3 text-xs text-danger-fg"><p role="alert">Search failed: {search.error.message}</p><button type="button" onClick={() => void search.refetch()} className="mt-2 underline">Retry search</button></div>}
        {visibleSources.length > SOURCE_PAGE_SIZES[0] && <div className="mt-3 flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5">
          <span role="status" className="text-xxs tabular-nums text-text-muted">{pageStart + 1}–{pageStart + pageSources.length} of {visibleSources.length}</span>
          <nav aria-label="Source pages" className="flex items-center gap-0.5">
            <button type="button" aria-label="First page" title="First page" disabled={page === 1} onClick={() => goToPage(1)} className={PAGER_BUTTON}><ChevronsLeft size={14} /></button>
            <button type="button" aria-label="Previous page" title="Previous page" disabled={page === 1} onClick={() => goToPage(page - 1)} className={PAGER_BUTTON}><ChevronLeft size={14} /></button>
            <button type="button" aria-label="Next page" title="Next page" disabled={page === pageCount} onClick={() => goToPage(page + 1)} className={PAGER_BUTTON}><ChevronRight size={14} /></button>
            <button type="button" aria-label="Last page" title="Last page" disabled={page === pageCount} onClick={() => goToPage(pageCount)} className={PAGER_BUTTON}><ChevronsRight size={14} /></button>
          </nav>
          <label className="ml-auto flex items-center gap-1.5 text-xxs text-text-muted">Show<select aria-label="Sources per page" value={pageSize} onChange={(event) => changePageSize(Number(event.target.value))} className="h-6 rounded-md border border-border-default bg-surface pl-1.5 pr-6 text-xxs text-text-primary">{SOURCE_PAGE_SIZES.map((size) => <option key={size} value={size}>{size}</option>)}</select>per page</label>
        </div>}
        <div className="mt-3 space-y-1" aria-label="Source list">{pageSources.map((source) => {
          const title = sourceTitle(source); const status = statusLabel(source); const isCurrent = selectedId === source.id;
          return <button key={source.id} type="button" onClick={() => openSource(source.id)} aria-current={isCurrent ? 'true' : undefined} className={`w-full min-w-0 rounded-lg border px-2.5 py-2.5 text-left transition-colors ${isCurrent ? 'border-accent/40 bg-accent-muted/35' : 'border-transparent hover:border-border-subtle hover:bg-surface-raised/60'}`}><span className="flex min-w-0 items-center gap-2.5"><span className="grid h-7 w-7 shrink-0 place-items-center rounded-md bg-surface-sunken text-accent">{source.kind === 'web' ? <Globe2 size={14} /> : source.kind === 'document' ? <BookOpen size={14} /> : <FileText size={14} />}</span><span className="min-w-0 flex-1"><span className="block truncate text-ui font-medium text-text-primary">{title}</span><span className="mt-0.5 block truncate text-xxs text-text-muted">{status}</span><span className="mt-1 flex flex-wrap gap-1"><span className="inline-block rounded-full border border-border-subtle px-1.5 py-px text-xxs text-text-secondary">{addedByLabel(source.addedBy, source.kind)}</span>{trustBySource.get(source.id) && <TrustLevelChip trust={trustBySource.get(source.id)!.trust} />}</span></span><ChevronRight size={14} className="shrink-0 text-text-muted" /></span></button>;
        })}{!visibleSources.length && <p className="rounded-lg bg-surface-sunken/60 p-3.5 text-xs leading-5 text-text-muted">{sources.length ? query ? 'No saved text matches this search and filter.' : 'No sources match this filter.' : 'No materials have been saved to this program yet.'}</p>}</div>
      </aside>

      <main className="min-w-0 rounded-xl border border-border-subtle bg-surface p-4 sm:p-6">
        {!selected ? <div className="grid min-h-64 place-items-center rounded-xl border border-dashed border-border-default bg-bg p-8 text-center"><div><BookOpen className="mx-auto text-accent" /><h3 className="mt-3 font-sans text-lg font-semibold tracking-tight text-text-primary">A library for this course</h3><p className="mt-2 max-w-sm text-sm leading-6 text-text-muted">Add a web page, a Library document, or your own text to build a source record with readable history.</p><button type="button" onClick={() => setAddOpen(true)} className="mt-4 inline-flex h-8 items-center rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action hover:bg-action-hover">Add first material</button></div></div> : <>
          <div className="flex flex-wrap items-start justify-between gap-3"><div className="min-w-0"><div className="flex flex-wrap items-center gap-2 text-xxs font-semibold uppercase tracking-wider text-accent">{selected.kind} <span className="text-text-muted">· {prettyPolicy(selected.freshnessPolicy)}</span><span className="rounded-full border border-border-subtle px-2 py-0.5 normal-case tracking-normal text-text-secondary">{addedByLabel(selected.addedBy, selected.kind)}</span></div>{selected.kind === 'pasted' && selected.addedBy === 'user' && <p className="mt-1 text-xxs text-text-muted">Pasted text has no public provenance; it is checked like any other source.</p>}<h3 className="mt-1 wrap-break-word font-sans text-lg font-semibold tracking-tight text-text-primary sm:text-xl">{selectedVersion?.title ?? sourceTitle(selected)}</h3>{selectedVersion?.publisher && <p className="mt-1 text-xs text-text-secondary">{selectedVersion.publisher}</p>}</div><div className="flex flex-wrap items-center gap-2"><button type="button" disabled={!detail.data} onClick={openInReader} className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-secondary transition-colors hover:border-border-strong hover:text-text-primary disabled:opacity-45"><BookOpen size={13} /> Open in reader</button>{selected.kind === 'web' && <button type="button" disabled={mutationBusy || selected.freshnessPolicy === 'fixed'} onClick={() => void runRefresh(selected)} className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-primary transition-colors hover:border-border-strong hover:bg-surface-raised disabled:opacity-45"><RefreshCw size={13} /> Check for changes</button>}</div></div>
          {selected.kind === 'web' && <div className="mt-4 flex min-w-0 flex-wrap items-center gap-3 border-t border-border-subtle pt-3.5"><label htmlFor="source-policy" className="w-full text-xs font-medium text-text-secondary sm:w-auto">Freshness policy</label><select id="source-policy" data-revision={selected.revision} disabled={mutationBusy || workspace.isFetching} value={selected.freshnessPolicy} onChange={(event) => void runPolicy(selected, event.target.value as LearningSourcePolicy)} className="h-8 w-full min-w-0 max-w-full rounded-lg border border-border-default bg-surface pl-3 pr-8 text-xs text-text-primary disabled:opacity-50 sm:w-auto"><option value="fixed">Fixed snapshot · pinned</option><option value="manual">Manual checks</option><option value="before_use">Before use</option></select><span className="min-w-0 flex-1 text-xxs leading-4 text-text-muted">Fixed pins this edition. Manual lets you decide when to check. Before use checks web sources before lesson preparation. A check cannot prove when the publisher last changed a page.</span></div>}
          {selected.pendingVersion && <section aria-label="Available update" className="mt-4 rounded-xl border border-warning/25 bg-warning-muted/35 p-4"><div className="flex flex-wrap items-start justify-between gap-3"><div><div className="text-xxs font-semibold uppercase tracking-wider text-warning-fg">Update available · saved edition stays active</div><p className="mt-1 text-xs leading-5 text-text-secondary">Compare the saved text before choosing whether future lesson preparation should use this version.</p></div><button type="button" disabled={mutationBusy} onClick={() => setSelectedVersionId(selected.pendingVersionId!)} className="inline-flex h-8 items-center rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-primary transition-colors hover:border-border-strong disabled:opacity-50">Review update</button></div><div className="mt-3 grid gap-3 sm:grid-cols-2"><div className="rounded-lg border border-border-subtle bg-surface p-3"><div className="text-xxs font-semibold uppercase tracking-wider text-text-muted">Current edition · v{selected.activeVersion?.versionNumber ?? '—'}</div><p className="mt-2 line-clamp-4 whitespace-pre-wrap text-xs leading-5 text-text-secondary">{selected.activeVersion?.excerpt ?? 'No active version'}</p></div><div className="rounded-lg border border-warning/25 bg-surface p-3"><div className="text-xxs font-semibold uppercase tracking-wider text-warning-fg">New representation · v{selected.pendingVersion.versionNumber}</div><p className="mt-2 line-clamp-4 whitespace-pre-wrap text-xs leading-5 text-text-secondary">{selected.pendingVersion.excerpt}</p></div></div>{selectedVersionId === selected.pendingVersion.id && <button type="button" disabled={mutationBusy} onClick={() => void runAdopt(selected)} className="mt-3 inline-flex h-8 items-center gap-2 rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action hover:bg-action-hover disabled:opacity-50"><Check size={14} /> Adopt this version</button>}</section>}
          {selected.latestCheck && <p className={`mt-3 flex items-start gap-2 rounded-lg px-3 py-2 text-xs leading-5 ${selected.latestCheck.status === 'failed' ? 'border border-danger/25 bg-danger-muted text-danger-fg' : 'bg-surface-sunken/70 text-text-muted'}`}><Clock3 size={14} className="mt-0.5 shrink-0" /><span>{selected.latestCheck.status === 'failed' ? `Last check failed · ${selected.latestCheck.message ?? 'The saved version was kept.'}` : selected.latestCheck.status === 'update_available' ? selected.pendingVersionId ? 'A newer representation is waiting for your review.' : 'A changed representation was adopted; this is the result of that earlier check.' : 'Last check found the same saved text.'} Checked {date(selected.latestCheck.checkedAt)}. This is an acquisition time, not a publisher update time.</span>{selected.latestCheck.status === 'failed' && selected.kind === 'web' && <button type="button" disabled={mutationBusy} onClick={() => void runRefresh(selected)} className="shrink-0 underline disabled:opacity-50">Retry</button>}</p>}
          {isLegacySource(selected) && <p className="mt-3 flex gap-2 rounded-lg border border-warning/25 bg-warning-muted/35 p-3 text-xs leading-5 text-warning-fg"><ShieldAlert size={14} className="mt-0.5 shrink-0" />This source began as a legacy bounded excerpt. The original complete text was not preserved, so this record may be truncated.</p>}
          <div className="mt-5 flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle pt-4"><div><div className="text-xxs font-semibold uppercase tracking-wider text-text-muted">Saved edition</div><div className="mt-0.5 text-xs text-text-secondary">{selectedVersion ? `Version ${selectedVersion.versionNumber} · captured ${date(selectedVersion.acquiredAt)}` : 'Choose a saved version'}</div></div><label className="flex items-center gap-2 text-xs text-text-muted">Version history<select aria-label="Source version history" value={selectedVersionId} onChange={(event) => setSelectedVersionId(event.target.value)} className="h-8 max-w-[220px] rounded-lg border border-border-default bg-surface pl-2.5 pr-8 text-xs text-text-primary">{selected.versions.map((version) => <option key={version.id} value={version.id}>v{version.versionNumber} · {version.title}</option>)}</select></label></div>
          {detail.isLoading ? <p role="status" className="py-8 text-sm text-text-muted">Opening saved version…</p> : detail.error ? <div className="py-8"><p role="alert" className="text-sm text-danger-fg">This saved version could not be opened: {detail.error.message}</p><button type="button" onClick={() => void detail.refetch()} className="mt-3 text-xs text-accent underline">Retry</button></div> : detail.data ? <>
            {detail.data.version.truncated && <p className="mt-4 rounded-lg border border-warning/25 bg-warning-muted/35 p-3 text-xs text-warning-fg">This saved text is bounded and may omit material after the captured limit.</p>}
            <SavedSourcePreview
              key={detail.data.version.id}
              fullText={detail.data.fullText}
              extractionVersion={detail.data.version.extractionVersion}
              wordCount={detail.data.version.wordCount}
            />
            <div className="mt-5 grid gap-5 border-t border-border-subtle pt-4 sm:grid-cols-2"><section><h4 className="text-xxs font-semibold uppercase tracking-wider text-text-muted">Provenance</h4><dl className="mt-2 space-y-1.5 text-xs text-text-secondary"><div><dt className="inline text-text-muted">Requested: </dt><dd className="inline break-all">{selected.requestedUrl ?? selected.origin}</dd></div><div><dt className="inline text-text-muted">Resolved: </dt><dd className="inline break-all">{detail.data.version.resolvedUrl ?? 'Not applicable'}</dd></div><div><dt className="inline text-text-muted">Captured: </dt><dd className="inline">{date(detail.data.version.acquiredAt)}</dd></div><div><dt className="inline text-text-muted">Words: </dt><dd className="inline">{detail.data.version.wordCount.toLocaleString()}</dd></div><div><dt className="inline text-text-muted">SHA-256: </dt><dd className="inline break-all font-mono text-xxs">{detail.data.version.contentSha256}</dd></div><div><dt className="inline text-text-muted">Extractor: </dt><dd className="inline">{detail.data.version.extractionVersion}</dd></div></dl></section><section><h4 className="text-xxs font-semibold uppercase tracking-wider text-text-muted">Used in this program</h4>{detail.data.usage.length ? <ul className="mt-2 space-y-2">{detail.data.usage.map((usage, index) => <li key={`${usage.lessonId}-${usage.referenceKind}-${index}`} className="border-l-2 border-accent/40 pl-3"><p className="text-xs font-medium text-text-primary">{usage.lessonTitle}</p><p className="mt-0.5 text-xxs text-text-muted">{usage.referenceKind}: {usage.referenceTitle}</p></li>)}</ul> : <p className="mt-2 text-xs leading-5 text-text-muted">No current lesson or assessment references this version.</p>}</section></div>
            <div className="mt-4 border-t border-border-subtle pt-4"><SourceTrustSection key={selected.id} programId={programId} sourceId={selected.id} sourceTitle={sourceTitle(selected)} titleOf={titleOfVersion} /></div>
          </> : <p className="py-8 text-sm text-text-muted">Select a version to read.</p>}
        </>}
      </main>
    </div>

    {query && search.data?.length ? <section className="mt-4 rounded-xl border border-border-subtle bg-surface p-4 sm:p-5"><h3 className="text-xs font-semibold uppercase tracking-wider text-text-muted">Matches in saved text</h3><div className="mt-3 grid gap-2 md:grid-cols-2">{search.data.map((result) => <button type="button" key={`${result.sourceId}-${result.versionId}`} onClick={() => openSource(result.sourceId, result.versionId)} className="rounded-xl border border-border-subtle bg-bg p-3 text-left transition-colors hover:border-border-strong"><span className="block text-xs font-medium text-text-primary">{result.title}</span><span className="mt-1 line-clamp-3 block whitespace-pre-wrap text-xs leading-5 text-text-secondary">{result.excerpt}</span></button>)}</div></section> : null}

    <AddSourceModal
      open={addOpen}
      onOpenChange={setAddOpen}
      programId={programId}
      triggerRef={addTriggerRef}
      mutationBusy={mutationBusy}
      checkWaiting={checkWaiting}
      onCheckWaitingChange={setCheckWaiting}
      recheckProgress={recheckProgress}
      operationMessage={operationMessage}
      retryingAdd={Boolean(retryOperation?.kind.startsWith('add-'))}
      onPerform={perform}
    />
  </div>;
}
