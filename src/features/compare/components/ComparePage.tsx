import { useCallback, useMemo, useState } from 'react';

import { useQuery } from '@tanstack/react-query';
import { Check, Columns3, FileText, Loader2, NotebookPen, Plus, Search, X } from 'lucide-react';
import { useSearchParams } from 'react-router';

import { EmptyState } from '@/components/EmptyState';
import { Button, PageHeader } from '@/components/ui';
import { useApi } from '@/contexts/ApiContext';
import { useCompareQuery } from '@/features/compare/hooks/useCompareQuery';
import { useQuickCapture } from '@/features/journal/shell';
import { FilePreviewModal } from '@/features/reading/viewers';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { LIBRARY_DOCUMENTS_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';
import { toast } from '@/stores/toastStore';
import type { CompareCellDto, CompareRowDto } from '@/types/api/compare';
import type { PassageLocator, SourceWithMetadata } from '@/types/domain/conversation';
import type { DocumentMetadata } from '@/types/domain/fileBrowser';

import { ColumnEditor, parseColumns } from './ColumnEditor';
import { CompareTable } from './CompareTable';
import { compareCitationSource } from '../model/compareCitationSource';
import { compareTableToMarkdown } from '../model/compareMarkdown';

function parseIds(value: string | null): string[] {
  if (!value) return [];
  return value
    .split(',')
    .map((id) => id.trim())
    .filter(Boolean);
}

/**
 * Compare — a table across a handful of documents, with a citation under every
 * answer that has one and "not stated" wherever a document does not answer.
 */
export function ComparePage() {
  const api = useApi();
  const navigate = useAppNavigate();
  const quickCapture = useQuickCapture();
  const [searchParams, setSearchParams] = useSearchParams();

  const urlIdsParam = searchParams.get('ids') ?? '';
  const urlColumnsParam = searchParams.get('columns') ?? '';
  const documentIds = useMemo(() => parseIds(urlIdsParam), [urlIdsParam]);
  const [syncedParams, setSyncedParams] = useState(() => ({
    ids: urlIdsParam,
    columns: urlColumnsParam,
  }));
  const [columnDraft, setColumnDraft] = useState(() => urlColumnsParam);
  const [columns, setColumns] = useState<string[]>(() => parseColumns(urlColumnsParam));
  const [hasRun, setHasRun] = useState(() => parseColumns(urlColumnsParam).length > 0);
  const [previewSource, setPreviewSource] = useState<SourceWithMetadata | null>(null);
  const [previewLocator, setPreviewLocator] = useState<PassageLocator | null>(null);
  const [pickerSelection, setPickerSelection] = useState<string[]>(() => parseIds(urlIdsParam));
  const [pickerSearch, setPickerSearch] = useState('');
  const [isAddPickerOpen, setIsAddPickerOpen] = useState(false);
  const [addSearch, setAddSearch] = useState('');

  const libraryQuery = useQuery<DocumentMetadata[]>({
    queryKey: LIBRARY_DOCUMENTS_QUERY_KEY,
    queryFn: async () => {
      if (typeof api.listAllDocuments !== 'function') return [];
      const result = await api.listAllDocuments();
      if (!result.ok) throw new Error(result.error);
      return result.data;
    },
    staleTime: 15_000,
  });
  const libraryDocs = useMemo(() => libraryQuery.data ?? [], [libraryQuery.data]);
  const docsById = useMemo(
    () => new Map(libraryDocs.map((doc) => [doc.id, doc])),
    [libraryDocs],
  );

  const isUrlSynced =
    syncedParams.ids === urlIdsParam && syncedParams.columns === urlColumnsParam;

  // Synchronize draft, active columns, and run state immediately when URL
  // parameters change externally so React Query never fires an unintended LLM
  // compare run with stale columns on the transition render.
  if (!isUrlSynced) {
    const idsChanged = syncedParams.ids !== urlIdsParam;
    const nextColumns = parseColumns(urlColumnsParam);
    setSyncedParams({ ids: urlIdsParam, columns: urlColumnsParam });
    setColumnDraft(urlColumnsParam);
    setColumns(nextColumns);
    setHasRun(nextColumns.length > 0);
    if (idsChanged) {
      setPickerSelection(parseIds(urlIdsParam));
      setPreviewSource(null);
      setPreviewLocator(null);
    }
  }

  const updateDocumentIds = useCallback(
    (nextIds: string[]) => {
      const deduped = Array.from(new Set(nextIds.filter(Boolean)));
      const nextIdsParam = deduped.join(',');
      const params = new URLSearchParams(searchParams);
      if (nextIdsParam) {
        params.set('ids', nextIdsParam);
      } else {
        params.delete('ids');
      }
      setSearchParams(params, { replace: true });
    },
    [searchParams, setSearchParams],
  );

  const togglePickerDoc = useCallback((docId: string) => {
    setPickerSelection((prev) =>
      prev.includes(docId) ? prev.filter((id) => id !== docId) : [...prev, docId],
    );
  }, []);

  const filteredPickerDocs = useMemo(() => {
    const q = pickerSearch.trim().toLowerCase();
    if (!q) return libraryDocs;
    return libraryDocs.filter(
      (doc) =>
        doc.fileName.toLowerCase().includes(q) ||
        doc.filePath.toLowerCase().includes(q) ||
        doc.typeBucket.toLowerCase().includes(q),
    );
  }, [libraryDocs, pickerSearch]);

  const availableToAddDocs = useMemo(() => {
    const selectedSet = new Set(documentIds);
    const q = addSearch.trim().toLowerCase();
    return libraryDocs.filter((doc) => {
      if (selectedSet.has(doc.id)) return false;
      if (!q) return true;
      return (
        doc.fileName.toLowerCase().includes(q) ||
        doc.filePath.toLowerCase().includes(q)
      );
    });
  }, [addSearch, documentIds, libraryDocs]);

  const query = useCompareQuery(documentIds, columns, hasRun && isUrlSynced);
  const table = query.data ?? null;

  const refetchCompare = query.refetch;

  const runCompare = useCallback(
    (next: string[]) => {
      // Same columns, same query key, `staleTime: Infinity` — React Query would
      // serve the cached table and the button would look broken. Ask again.
      const unchanged =
        hasRun &&
        next.length === columns.length &&
        next.every((column, index) => column === columns[index]);

      const nextColumnsParam = next.join(', ');
      setSyncedParams({ ids: urlIdsParam, columns: nextColumnsParam });
      setColumns(next);
      setHasRun(true);
      const params = new URLSearchParams(searchParams);
      params.set('columns', nextColumnsParam);
      setSearchParams(params, { replace: true });

      if (unchanged) {
        void refetchCompare();
      }
    },
    [columns, hasRun, refetchCompare, searchParams, setSearchParams, urlIdsParam],
  );

  const openCitation = useCallback((row: CompareRowDto, cell: CompareCellDto) => {
    const source = compareCitationSource(row, cell);
    if (!source || !cell.citation) return;
    // The cited sentence is what the reader should land on, not the top of the
    // file. `chunkId` identifies the passage; `text` is what locates it.
    setPreviewLocator({
      text: cell.citation.excerpt,
      chunkId: cell.citation.chunkId,
    });
    setPreviewSource(source);
  }, []);

  const allCitations = useMemo<SourceWithMetadata[]>(
    () =>
      (table?.rows ?? []).flatMap((row) =>
        (row.cells ?? [])
          .map((cell) => compareCitationSource(row, cell))
          .filter((source): source is SourceWithMetadata => source !== null),
      ),
    [table],
  );
  const previewIndex = useMemo(() => {
    if (!previewSource) return -1;
    return allCitations.findIndex(
      (candidate) =>
        candidate.citationId === previewSource.citationId &&
        candidate.chunkId === previewSource.chunkId &&
        candidate.documentId === previewSource.documentId,
    );
  }, [allCitations, previewSource]);

  const saveToJournal = useCallback(async () => {
    if (!table) return;
    const result = await quickCapture(compareTableToMarkdown(table));
    if (!result.ok) {
      toast.error('Could not write to the journal', { message: result.error });
      return;
    }
    const { noteId, noteTitle } = result.data;
    toast.success(`Comparison saved to "${noteTitle}".`, {
      action: {
        label: 'Open',
        onClick: () =>
          navigate(`/journals?${new URLSearchParams({ noteId }).toString()}`),
      },
    });
  }, [navigate, quickCapture, table]);

  // The column editor right below counts its own columns.
  const metaLine = `${documentIds.length} ${documentIds.length === 1 ? 'document' : 'documents'}`;

  const body = (() => {
    if (documentIds.length < 2) {
      if (libraryDocs.length === 0) {
        return (
          <div className="rounded-xl border border-border-subtle bg-surface p-6">
            <EmptyState
              className="py-16"
              icon={<Columns3 />}
              title="Nothing to compare yet"
              description="Select two or more documents in the Library to compare them."
              action={{ label: 'Open Library', onClick: () => navigate('/files'), shortcut: '⌘2' }}
            />
          </div>
        );
      }

      return (
        <section
          aria-label="Choose documents to compare"
          className="rounded-xl border border-border-subtle bg-surface p-5 shadow-sm"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <h2 className="font-sans text-md font-semibold tracking-[-0.015em] text-text-primary">
                Select documents to compare
              </h2>
              <p className="mt-1 text-sm text-text-secondary">
                Choose two or more documents from your Library to build a side-by-side comparison table.
              </p>
            </div>
            <div className="flex items-center gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => navigate('/files')}
              >
                Open Library
              </Button>
              <Button
                type="button"
                size="sm"
                disabled={pickerSelection.length < 2}
                onClick={() => updateDocumentIds(pickerSelection)}
              >
                Compare {pickerSelection.length > 0 ? `(${pickerSelection.length})` : ''}
              </Button>
            </div>
          </div>

          <div className="relative mt-4">
            <Search
              className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-text-muted"
              strokeWidth={1.75}
              aria-hidden="true"
            />
            <input
              type="text"
              value={pickerSearch}
              onChange={(event) => setPickerSearch(event.target.value)}
              placeholder="Filter library documents…"
              aria-label="Filter library documents"
              className="h-9 w-full rounded-lg border border-border-default bg-bg pl-8 pr-8 text-ui text-text-primary outline-hidden transition-[border-color,box-shadow] duration-fast placeholder:text-text-muted hover:border-border-strong focus-visible:border-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
            />
            {pickerSearch ? (
              <button
                type="button"
                aria-label="Clear filter"
                onClick={() => setPickerSearch('')}
                className="absolute right-2 top-1/2 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded-md text-text-muted hover:text-text-primary"
              >
                <X className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            ) : null}
          </div>

          <div className="mt-3 max-h-[340px] divide-y divide-border-subtle overflow-y-auto rounded-lg border border-border-subtle bg-bg">
            {filteredPickerDocs.length === 0 ? (
              <p className="px-4 py-6 text-center text-sm text-text-muted">
                No documents match “{pickerSearch}”.
              </p>
            ) : (
              filteredPickerDocs.map((doc) => {
                const checked = pickerSelection.includes(doc.id);
                return (
                  <button
                    key={doc.id}
                    type="button"
                    role="checkbox"
                    aria-checked={checked}
                    onClick={() => togglePickerDoc(doc.id)}
                    className="row-hover flex w-full items-center gap-3 px-3.5 py-2.5 text-left transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                  >
                    <span
                      aria-hidden="true"
                      className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors ${
                        checked
                          ? 'border-accent bg-accent text-accent-fg'
                          : 'border-border-strong bg-surface'
                      }`}
                    >
                      {checked ? <Check className="h-3 w-3" strokeWidth={2.25} /> : null}
                    </span>
                    <FileText className="h-4 w-4 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate text-ui font-medium text-text-primary">
                      {doc.fileName}
                    </span>
                    <span className="shrink-0 text-xs text-text-muted">
                      {doc.typeBucket}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </section>
      );
    }
    if (!hasRun || columns.length === 0) return null;
    if (query.isPending || query.isFetching) {
      return (
        <div className="rounded-xl border border-border-subtle bg-surface p-6">
          <p className="inline-flex items-center gap-2 text-sm text-text-tertiary">
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            Reading {documentIds.length} {documentIds.length === 1 ? 'document' : 'documents'}…
          </p>
        </div>
      );
    }
    if (query.error) {
      return (
        <div className="space-y-3 rounded-xl border border-border-subtle bg-surface p-6">
          <p className="text-sm text-danger-fg">
            Couldn’t build the table. {query.error.message}
          </p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void query.refetch()}
          >
            Try again
          </Button>
        </div>
      );
    }
    if (!table || table.rows.length === 0) {
      return (
        <div className="rounded-xl border border-border-subtle bg-surface p-6">
          <p className="text-sm text-text-tertiary">Nothing to compare.</p>
        </div>
      );
    }
    return (
      <>
        <CompareTable table={table} onOpenCitation={openCitation} />
        <p className="mt-4 text-xs text-text-muted">
          Filled by {table.modelName}.
        </p>
      </>
    );
  })();

  return (
    <main className="h-full overflow-y-auto bg-bg">
      <div className="mx-auto w-full max-w-[1100px] px-8 pt-8 pb-16">
        <PageHeader
          title="Compare"
          meta={metaLine}
          actions={
            table ? (
              <Button
                type="button"
                variant="outline"
                onClick={() => void saveToJournal()}
              >
                <NotebookPen className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" />
                Save to journal
              </Button>
            ) : undefined
          }
        />

        {documentIds.length >= 2 ? (
          <>
            <div className="mb-4 flex flex-wrap items-center gap-2" aria-label="Compared documents">
              {documentIds.map((docId) => {
                const doc = docsById.get(docId);
                const rowMatch = table?.rows.find((row) => row.documentId === docId);
                const label = doc?.fileName ?? rowMatch?.title ?? docId;
                return (
                  <span
                    key={docId}
                    className="inline-flex max-w-[240px] items-center gap-1.5 rounded-full border border-border-subtle bg-surface pl-2.5 pr-1.5 py-1 text-xs font-medium text-text-primary"
                  >
                    <FileText className="h-3 w-3 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
                    <span className="truncate" title={label}>
                      {label}
                    </span>
                    <button
                      type="button"
                      aria-label={`Remove ${label} from comparison`}
                      onClick={() => updateDocumentIds(documentIds.filter((id) => id !== docId))}
                      className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <X className="h-3 w-3" strokeWidth={2} aria-hidden="true" />
                    </button>
                  </span>
                );
              })}

              {libraryDocs.length > documentIds.length ? (
                <div className="relative">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => setIsAddPickerOpen((open) => !open)}
                    aria-expanded={isAddPickerOpen}
                    className="h-7 rounded-full px-2.5 text-xs"
                  >
                    <Plus className="h-3 w-3" strokeWidth={1.75} aria-hidden="true" />
                    Add document
                  </Button>
                  {isAddPickerOpen ? (
                    <div
                      role="dialog"
                      aria-label="Add document to comparison"
                      className="absolute left-0 top-full z-30 mt-1.5 w-72 overflow-hidden rounded-xl border border-border-default bg-surface p-2 shadow-lg"
                    >
                      <div className="relative">
                        <Search
                          className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-text-muted"
                          strokeWidth={1.75}
                          aria-hidden="true"
                        />
                        <input
                          type="text"
                          value={addSearch}
                          onChange={(event) => setAddSearch(event.target.value)}
                          placeholder="Search documents…"
                          aria-label="Search documents to add"
                          autoFocus
                          className="h-8 w-full rounded-lg border border-border-default bg-bg pl-7 pr-2 text-xs text-text-primary outline-hidden placeholder:text-text-muted focus-visible:border-accent/60"
                        />
                      </div>
                      <div className="mt-1.5 max-h-48 overflow-y-auto">
                        {availableToAddDocs.length === 0 ? (
                          <p className="px-2 py-3 text-center text-xs text-text-muted">
                            No matching documents
                          </p>
                        ) : (
                          availableToAddDocs.map((doc) => (
                            <button
                              key={doc.id}
                              type="button"
                              onClick={() => {
                                updateDocumentIds([...documentIds, doc.id]);
                                setAddSearch('');
                                setIsAddPickerOpen(false);
                              }}
                              className="row-hover flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs text-text-primary"
                            >
                              <FileText className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
                              <span className="truncate">{doc.fileName}</span>
                            </button>
                          ))
                        )}
                      </div>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>

            <ColumnEditor
              value={columnDraft}
              onChange={setColumnDraft}
              onSubmit={runCompare}
              isRunning={query.isFetching}
            />
          </>
        ) : null}

        {body}
      </div>

      <FilePreviewModal
        isOpen={previewSource !== null}
        onClose={() => {
          setPreviewSource(null);
          setPreviewLocator(null);
        }}
        source={previewSource}
        initialLocator={previewLocator}
        citations={allCitations}
        citationIndex={previewIndex >= 0 ? previewIndex : undefined}
        onCitationIndexChange={(nextIndex) => {
          const next = allCitations[nextIndex];
          if (!next) return;
          setPreviewSource(next);
          setPreviewLocator({ text: next.excerpt ?? next.content, chunkId: next.chunkId });
        }}
      />
    </main>
  );
}
