import { fetchCorpusShape } from '@/features/corpus-shape';
import { composeIngestSummary } from '@/features/files/components/IngestHub/ingestSummary';
import {
  type BatchImportItem,
  type BatchUrlImportResults,
  useBatchUrlImportStore,
} from '@/features/files/stores/batchUrlImportStore';
import { useFileBrowserStore } from '@/features/files/stores/fileBrowserStore';
import type { ApiClient } from '@/lib/api/api';
import { queryClient as defaultQueryClient } from '@/lib/query/queryClient';
import { onJobStatus } from '@/shared/jobs/jobs';
import { navigateApp } from '@/shared/navigation/appNavigator';
import { invalidateAfterLibraryMutation } from '@/shared/queryKeys/libraryKeys';
import { toast } from '@/stores/toastStore';
import type { CorpusShapeDto } from '@/types';
import type { BatchJobItem } from '@/types/api/batch';
import { listAllBatchJobs } from '@/utils/files/batchHistory';
import { cancelBatchJob, getBatchJobStatus, startBatchUrlImport } from '@/utils/files/batchImport';

import type { QueryClient } from '@tanstack/react-query';

const BATCH_POLL_INTERVAL_MS = 800;
const BATCH_POLL_TIMEOUT_MS = 180000;
const MAX_CONSECUTIVE_POLL_ERRORS = 5;
/** Bound concurrent IPC/HTTP preview fetches when pasting large URL lists. */
const MAX_CONCURRENT_URL_PREVIEWS = 6;
const ACTIVE_JOB_STATUSES = new Set(['pending', 'running', 'processing', 'in_progress']);

export const BATCH_URL_JOB_STATUS_ROOT = ['batch-jobs', 'url-import'] as const;
export const batchUrlJobStatusKey = (jobId: string) =>
  [...BATCH_URL_JOB_STATUS_ROOT, jobId] as const;

function formatInvokeError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) {
    return String((err as { message?: string }).message);
  }
  try {
    return JSON.stringify(err);
  } catch {
    return "Couldn't fetch preview";
  }
}

function isValidUrl(text: string): boolean {
  try {
    const url = new URL(text);
    return ['http:', 'https:'].includes(url.protocol);
  } catch {
    return false;
  }
}

function normalizeUrl(text: string): string | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  if (isValidUrl(trimmed)) return trimmed;
  if (/^[a-z0-9.-]+\.[a-z]{2,}/i.test(trimmed)) {
    const candidate = `https://${trimmed}`;
    return isValidUrl(candidate) ? candidate : null;
  }
  return null;
}

function extractUrls(text: string): string[] {
  const lines = text.split('\n');
  const urls = new Set<string>();

  for (const line of lines) {
    const normalized = normalizeUrl(line);
    if (normalized) {
      urls.add(normalized);
    }
  }

  return Array.from(urls);
}

/** Reset library filters and navigate to `/files` via the app router. */
export const openLibraryRoot = (): void => {
  const library = useFileBrowserStore.getState();
  library.setScope({ kind: 'all' });
  library.setSearchQuery('');
  library.setFilterByType(null);
  library.setFilterBySource('all');
  navigateApp('/files');
};

async function loadCorpusShapeSafe(api: ApiClient): Promise<CorpusShapeDto | null> {
  try {
    return await fetchCorpusShape(api);
  } catch {
    return null;
  }
}

function mapBackendItemUpdate(batchItem: BatchJobItem): Partial<BatchImportItem> | null {
  const itemStatus = (batchItem.status ?? '').toLowerCase();
  if (itemStatus === 'completed') {
    return { status: 'success', error: undefined };
  }
  if (itemStatus === 'failed') {
    return {
      status: 'error',
      error: batchItem.errorMessage ?? 'Import failed',
    };
  }
  if (itemStatus === 'cancelled' || itemStatus === 'canceled') {
    return { status: 'error', error: 'Import cancelled' };
  }
  if (itemStatus === 'processing' || itemStatus === 'running' || itemStatus === 'pending') {
    return { status: 'importing' };
  }
  return null;
}

function hydrateItemsFromBackend(backendItems: BatchJobItem[]): {
  items: BatchImportItem[];
  urlText: string;
} {
  const hydrated: BatchImportItem[] = [];
  const seen = new Set<string>();

  for (const [index, entry] of backendItems.entries()) {
    const target = entry.target ?? entry.url ?? '';
    if (!target || seen.has(target)) continue;
    seen.add(target);
    const mapped = mapBackendItemUpdate(entry);
    hydrated.push({
      id: entry.itemId || `reattached-${index}-${target}`,
      url: target,
      status: mapped?.status ?? 'importing',
      error: mapped?.error,
      selected: true,
    });
  }

  return {
    items: hydrated,
    urlText: hydrated.map((item) => item.url).join('\n'),
  };
}

type TerminalOutcome = 'completed' | 'failed' | 'cancelled' | 'interrupted';

/**
 * Coordinates URL preview parsing and active batch URL import job tracking
 * over the shared `jobs://status` bus + TanStack Query, without scattering
 * loose mutable globals across the module.
 */
class BatchUrlImportController {
  private runCounter = 0;
  private parseGeneration = 0;
  private busy = false;
  private cancelling = false;
  private pollTimer: ReturnType<typeof setTimeout> | undefined;
  private parseTimer: ReturnType<typeof setTimeout> | undefined;
  private lastParsedText = '';
  private parsePending = false;
  private retryPollFn: (() => Promise<void>) | null = null;
  private unsubscribeJobStatus: (() => void) | null = null;
  private activeQueryClient: QueryClient = defaultQueryClient;
  private notifiedRunId: number | null = null;
  private readonly notifiedJobIds = new Set<string>();
  private onImportCompleteHandler: ((results: BatchUrlImportResults) => void) | null = null;

  private stopTracking(): void {
    clearTimeout(this.pollTimer);
    this.pollTimer = undefined;
    this.unsubscribeJobStatus?.();
    this.unsubscribeJobStatus = null;
  }

  private notifyCompletionOnce(
    run: number,
    jobId: string,
    results: BatchUrlImportResults,
    api: ApiClient,
    outcome: TerminalOutcome = 'completed',
    errorMessage?: string,
  ): void {
    if (this.notifiedRunId === run || this.notifiedJobIds.has(jobId)) return;
    this.notifiedRunId = run;
    this.notifiedJobIds.add(jobId);

    if (this.onImportCompleteHandler) {
      this.onImportCompleteHandler(results);
      return;
    }

    if (outcome === 'cancelled') {
      toast.info('URL import cancelled');
      return;
    }

    if (outcome === 'failed' || outcome === 'interrupted') {
      toast.error(errorMessage ?? (outcome === 'interrupted' ? 'URL import interrupted' : 'URL import failed'));
      return;
    }

    if (results.failed > 0) {
      toast.error(`Couldn't import ${results.failed} ${results.failed === 1 ? 'URL' : 'URLs'}`);
      return;
    }

    void (async () => {
      const shape = await loadCorpusShapeSafe(api);
      const summary = composeIngestSummary('URL', results.successful, shape);
      toast.success(summary.title, {
        ...(summary.message ? { message: summary.message } : {}),
        action: { label: 'Open Library', onClick: openLibraryRoot },
      });
    })();
  }

  private startTrackingJob(
    jobId: string,
    run: number,
    selectedSnapshot: BatchImportItem[],
    api: ApiClient,
    queryClient: QueryClient,
    initialRunError: string | null = null,
  ): void {
    this.stopTracking();
    this.activeQueryClient = queryClient;

    let lastProgressAt = Date.now();
    let lastProgressSignature: string | null = null;
    let consecutiveErrors = 0;
    let inFlight = false;
    let checkAgain = false;
    let selected = selectedSnapshot;
    let itemIdsByTarget = new Map(selected.map((item) => [item.url, item.id]));
    useBatchUrlImportStore.setState({ runError: initialRunError });

    const scheduleFallbackCheck = () => {
      clearTimeout(this.pollTimer);
      this.pollTimer = setTimeout(() => {
        void checkJobStatus();
      }, BATCH_POLL_INTERVAL_MS);
    };

    const checkJobStatus = async (): Promise<void> => {
      if (this.runCounter !== run) return;
      if (inFlight) {
        checkAgain = true;
        return;
      }
      inFlight = true;
      clearTimeout(this.pollTimer);
      this.pollTimer = undefined;

      try {
        const statusKey = batchUrlJobStatusKey(jobId);
        // Always read live job progress even if system/fake clocks move backwards.
        queryClient.removeQueries({ queryKey: statusKey, exact: true });
        const status = await queryClient.fetchQuery({
          queryKey: statusKey,
          queryFn: () => getBatchJobStatus(jobId, api),
          staleTime: 0,
          gcTime: 0,
          retry: false,
        });
        if (this.runCounter !== run) return;

        consecutiveErrors = 0;

        if (selected.length === 0 && Array.isArray(status.items) && status.items.length > 0) {
          const currentItems = useBatchUrlImportStore.getState().items;
          if (currentItems.length === 0) {
            const hydrated = hydrateItemsFromBackend(status.items);
            selected = hydrated.items;
            itemIdsByTarget = new Map(selected.map((item) => [item.url, item.id]));
            const nextUrlText = useBatchUrlImportStore.getState().urlText || hydrated.urlText;
            this.lastParsedText = nextUrlText;
            this.parsePending = false;
            useBatchUrlImportStore.setState({
              items: hydrated.items,
              urlText: nextUrlText,
            });
          } else {
            selected = currentItems.filter((item) => item.selected);
            itemIdsByTarget = new Map(selected.map((item) => [item.url, item.id]));
          }
        }

        const normalizedStatus = status.status?.toLowerCase?.() ?? '';
        const completedCount = status.completedItems ?? status.completed_items ?? 0;
        const failedCount = status.failedItems ?? status.failed_items ?? 0;
        const backendTotal = status.totalItems ?? status.total_items;
        const totalCount = backendTotal ?? selected.length;
        const processedCount = completedCount + failedCount;
        const computedProgress = totalCount > 0
          ? Math.min(100, Math.round((processedCount / totalCount) * 100))
          : 0;

        const itemSignature = Array.isArray(status.items)
          ? status.items.map((entry) => `${entry.itemId}:${entry.status}`).join(',')
          : '';
        const progressSignature = `${normalizedStatus}|${completedCount}|${failedCount}|${totalCount}|${itemSignature}`;
        if (lastProgressSignature !== progressSignature) {
          lastProgressSignature = progressSignature;
          lastProgressAt = Date.now();
        }

        useBatchUrlImportStore.setState({
          runError: null,
          progress: Number.isFinite(status.progress) ? status.progress : computedProgress,
          importStats: {
            success: completedCount,
            error: failedCount,
            total: totalCount,
          },
        });

        if (Array.isArray(status.items) && status.items.length > 0) {
          const updatesById = new Map<string, Partial<BatchImportItem>>();
          for (const batchItem of status.items) {
            const targetId = itemIdsByTarget.get(batchItem.target ?? batchItem.url ?? '');
            if (!targetId) continue;
            const mapped = mapBackendItemUpdate(batchItem);
            if (mapped) {
              updatesById.set(targetId, mapped);
            }
          }
          if (updatesById.size > 0) {
            useBatchUrlImportStore.setState((state) => ({
              items: state.items.map((item) => {
                const patch = updatesById.get(item.id);
                return patch ? { ...item, ...patch } : item;
              }),
            }));
          }
        } else if (selected.length > 0) {
          const updatesById = new Map<string, Partial<BatchImportItem>>();
          selected.forEach((item, index) => {
            if (index < completedCount) {
              updatesById.set(item.id, { status: 'success', error: undefined });
            } else if (index < processedCount) {
              updatesById.set(item.id, { status: 'error', error: 'Import failed' });
            } else if (normalizedStatus === 'running' || normalizedStatus === 'pending') {
              updatesById.set(item.id, { status: 'importing' });
            }
          });
          if (updatesById.size > 0) {
            useBatchUrlImportStore.setState((state) => ({
              items: state.items.map((item) => {
                const patch = updatesById.get(item.id);
                return patch ? { ...item, ...patch } : item;
              }),
            }));
          }
        }

        const reachedTerminalStatus = ['completed', 'failed', 'cancelled', 'canceled', 'interrupted'].includes(
          normalizedStatus,
        );
        const reachedExpectedCount = totalCount > 0 && processedCount >= totalCount;
        const timedOut = Date.now() - lastProgressAt >= BATCH_POLL_TIMEOUT_MS;

        if (timedOut && !reachedTerminalStatus && !reachedExpectedCount) {
          console.warn('[BatchImport] Polling timed out', { jobId, status });
          this.busy = false;
          this.stopTracking();
          useBatchUrlImportStore.setState((state) => ({
            isImporting: false,
            runError: 'Import status timed out',
            items: state.items.map((item) =>
              itemIdsByTarget.has(item.url) && item.status !== 'success'
                ? { ...item, status: 'error', error: 'Import status timed out' }
                : item,
            ),
          }));
          return;
        }

        if (reachedTerminalStatus || reachedExpectedCount) {
          this.busy = false;
          this.retryPollFn = null;
          this.stopTracking();
          const outcome: TerminalOutcome =
            normalizedStatus === 'cancelled' || normalizedStatus === 'canceled'
              ? 'cancelled'
              : normalizedStatus === 'interrupted'
                ? 'interrupted'
                // The backend also calls a job failed when some of its URLs were.
                : normalizedStatus === 'failed' && !reachedExpectedCount
                  ? 'failed'
                  : 'completed';
          const isAbnormalTerminal = outcome !== 'completed';
          const terminalReason =
            outcome === 'cancelled'
              ? 'Import cancelled'
              : outcome === 'interrupted'
                ? 'Import was interrupted before finishing'
                : outcome === 'failed'
                  ? 'URL import failed'
                  : null;
          const effectiveFailed = isAbnormalTerminal
            ? Math.max(failedCount, Math.max(0, totalCount - completedCount))
            : failedCount;
          const results: BatchUrlImportResults = {
            successful: completedCount,
            failed: effectiveFailed,
          };
          useBatchUrlImportStore.setState((state) => ({
            activeJobId: null,
            progress: isAbnormalTerminal ? computedProgress : 100,
            isImporting: false,
            runError: terminalReason,
            importStats: {
              success: completedCount,
              error: effectiveFailed,
              total: totalCount,
            },
            ...(isAbnormalTerminal && terminalReason
              ? {
                  items: state.items.map((item) =>
                    itemIdsByTarget.has(item.url) && item.status !== 'success' && item.status !== 'error'
                      ? { ...item, status: 'error' as const, error: terminalReason }
                      : item,
                  ),
                }
              : {}),
          }));
          if (completedCount > 0 || outcome === 'completed') {
            void invalidateAfterLibraryMutation(queryClient, { includeSpaces: true });
          }
          this.notifyCompletionOnce(run, jobId, results, api, outcome, terminalReason ?? undefined);
          return;
        }

        scheduleFallbackCheck();
      } catch (error) {
        if (this.runCounter !== run) return;
        console.error('[BatchImport] Polling error:', error);
        consecutiveErrors += 1;
        const message = formatInvokeError(error);
        if (consecutiveErrors < MAX_CONSECUTIVE_POLL_ERRORS) {
          useBatchUrlImportStore.setState({
            isImporting: true,
            runError: message,
          });
          scheduleFallbackCheck();
          return;
        }
        this.busy = false;
        this.stopTracking();
        useBatchUrlImportStore.setState({
          isImporting: false,
          runError: message,
        });
      } finally {
        inFlight = false;
        if (checkAgain && this.runCounter === run && this.busy) {
          checkAgain = false;
          void checkJobStatus();
        }
      }
    };

    const attachJobBus = () => {
      this.unsubscribeJobStatus?.();
      this.unsubscribeJobStatus = onJobStatus((job) => {
        if (this.runCounter !== run || job.id !== jobId) return;
        void checkJobStatus();
      });
    };

    this.retryPollFn = async () => {
      clearTimeout(this.pollTimer);
      this.pollTimer = undefined;
      lastProgressAt = Date.now();
      consecutiveErrors = 0;
      this.busy = true;
      attachJobBus();
      useBatchUrlImportStore.setState({
        runError: null,
        isImporting: true,
      });
      await checkJobStatus();
    };

    attachJobBus();
    void checkJobStatus();
  }

  private async fetchItemPreview(
    itemId: string,
    url: string,
    generation: number,
    api: ApiClient,
  ): Promise<void> {
    useBatchUrlImportStore.setState((state) => {
      if (generation !== this.parseGeneration) return state;
      return {
        items: state.items.map((item) =>
          item.id === itemId ? { ...item, status: 'fetching' } : item,
        ),
      };
    });

    try {
      const result = await api.fetchUrlPreview(url);
      if (generation !== this.parseGeneration) return;
      if (!result.ok) {
        throw new Error(result.error);
      }
      const preview = result.data;
      useBatchUrlImportStore.setState((state) => {
        if (generation !== this.parseGeneration) return state;
        return {
          items: state.items.map((item) =>
            item.id === itemId ? { ...item, preview, status: 'ready' } : item,
          ),
        };
      });
    } catch (err) {
      if (generation !== this.parseGeneration) return;
      console.error('Preview failed:', err);
      const errorMessage = formatInvokeError(err);
      useBatchUrlImportStore.setState((state) => {
        if (generation !== this.parseGeneration) return state;
        return {
          items: state.items.map((item) =>
            item.id === itemId
              ? {
                  ...item,
                  status: 'error',
                  error: errorMessage,
                }
              : item,
          ),
        };
      });
    }
  }

  private parseUrlsIntoStore(text: string, api: ApiClient): void {
    const generation = ++this.parseGeneration;
    this.lastParsedText = text;
    this.parsePending = false;
    const urls = extractUrls(text);
    const newItems: BatchImportItem[] = urls.map((url, index) => ({
      id: `${Date.now()}-${index}-${Math.random()}`,
      url,
      status: 'idle',
      selected: true,
    }));

    useBatchUrlImportStore.setState({ items: newItems });

    let nextIndex = 0;
    const workerCount = Math.min(MAX_CONCURRENT_URL_PREVIEWS, newItems.length);
    const runPreviewWorker = async (): Promise<void> => {
      while (nextIndex < newItems.length && generation === this.parseGeneration) {
        const item = newItems[nextIndex];
        nextIndex += 1;
        if (!item) break;
        await this.fetchItemPreview(item.id, item.url, generation, api);
      }
    };
    for (let i = 0; i < workerCount; i += 1) {
      void runPreviewWorker();
    }
  }

  private async findActiveBackendUrlJob(api: ApiClient): Promise<string | null> {
    if (typeof api.listBatchJobs !== 'function') return null;
    try {
      const jobs = await listAllBatchJobs(api);
      const active = jobs.find(
        (job) =>
          job.jobType === 'url_import' &&
          ACTIVE_JOB_STATUSES.has(job.status.toLowerCase()),
      );
      return active ? active.jobId || active.id : null;
    } catch {
      return null;
    }
  }

  setText(text: string, api: ApiClient): void {
    this.parsePending = true;
    useBatchUrlImportStore.getState().setUrlTextOnly(text);
    clearTimeout(this.parseTimer);
    this.parseTimer = setTimeout(() => {
      this.parseUrlsIntoStore(text, api);
    }, 500);
  }

  cancelPendingParse(): void {
    clearTimeout(this.parseTimer);
    this.parseTimer = undefined;
  }

  flushPendingParse(api: ApiClient): void {
    const state = useBatchUrlImportStore.getState();
    if (this.busy || state.isImporting || state.activeJobId !== null) return;
    if (!this.parsePending && state.urlText === this.lastParsedText) return;
    clearTimeout(this.parseTimer);
    this.parseTimer = undefined;
    this.parseUrlsIntoStore(state.urlText, api);
  }

  registerCompleteHandler(
    handler: ((results: BatchUrlImportResults) => void) | undefined,
  ): () => void {
    this.onImportCompleteHandler = handler ?? null;
    return () => {
      if (this.onImportCompleteHandler === (handler ?? null)) {
        this.onImportCompleteHandler = null;
      }
    };
  }

  async reattachActiveJob(
    api: ApiClient,
    queryClient: QueryClient = defaultQueryClient,
  ): Promise<void> {
    const state = useBatchUrlImportStore.getState();
    if (
      this.busy ||
      state.isImporting ||
      state.activeJobId !== null ||
      state.items.length > 0 ||
      state.urlText.trim().length > 0
    ) {
      return;
    }
    const jobId = await this.findActiveBackendUrlJob(api);
    if (!jobId || this.notifiedJobIds.has(jobId)) return;
    const latest = useBatchUrlImportStore.getState();
    if (
      this.busy ||
      latest.isImporting ||
      latest.activeJobId !== null ||
      latest.items.length > 0 ||
      latest.urlText.trim().length > 0
    ) {
      return;
    }

    this.busy = true;
    const run = ++this.runCounter;
    useBatchUrlImportStore.setState({
      isImporting: true,
      activeJobId: jobId,
      runError: null,
    });
    this.startTrackingJob(jobId, run, [], api, queryClient);
  }

  async startRun(
    api: ApiClient,
    queryClient: QueryClient = defaultQueryClient,
  ): Promise<void> {
    const initial = useBatchUrlImportStore.getState();
    if (this.busy || initial.isImporting || initial.activeJobId !== null) return;
    const selected = initial.items.filter(
      (item) => item.selected && item.status !== 'success' && item.status !== 'importing',
    );

    if (selected.length === 0) {
      return;
    }

    this.busy = true;
    this.parseGeneration += 1;
    this.parsePending = false;
    clearTimeout(this.parseTimer);
    this.parseTimer = undefined;
    const run = ++this.runCounter;

    useBatchUrlImportStore.setState({
      isImporting: true,
      runError: null,
      progress: 0,
      importStats: { success: 0, error: 0, total: selected.length },
    });

    try {
      const jobId = await startBatchUrlImport(
        selected.map((item) => item.url),
        { extractArticle: initial.options.extractArticle },
        api,
      );
      if (this.runCounter !== run) return;
      useBatchUrlImportStore.setState({ activeJobId: jobId });
      this.startTrackingJob(jobId, run, selected, api, queryClient);
    } catch (error) {
      if (this.runCounter !== run) return;
      console.error('[BatchImport] Start error:', error);
      this.busy = false;
      useBatchUrlImportStore.setState({
        isImporting: false,
        runError: formatInvokeError(error),
      });
    }
  }

  async retryPoll(): Promise<void> {
    await this.retryPollFn?.();
  }

  async cancel(api: ApiClient): Promise<void> {
    const jobId = useBatchUrlImportStore.getState().activeJobId;
    if (!jobId || this.cancelling) return;
    const run = this.runCounter;
    this.cancelling = true;
    useBatchUrlImportStore.setState({ isCancelling: true });
    try {
      await cancelBatchJob(jobId, api);
      if (this.runCounter !== run) return;
      this.runCounter += 1;
      this.stopTracking();
      this.retryPollFn = null;
      this.busy = false;
      useBatchUrlImportStore.setState((state) => ({
        activeJobId: null,
        isImporting: false,
        runError: null,
        progress: 0,
        items: state.items.map((item) =>
          item.selected && item.status !== 'success'
            ? { ...item, status: 'error', error: 'Import cancelled' }
            : item,
        ),
      }));
    } catch (error) {
      if (this.runCounter === run) {
        useBatchUrlImportStore.setState({ runError: formatInvokeError(error) });
      }
    } finally {
      this.cancelling = false;
      useBatchUrlImportStore.setState({ isCancelling: false });
    }
  }

  reset(): void {
    this.runCounter += 1;
    this.parseGeneration += 1;
    this.busy = false;
    this.cancelling = false;
    this.stopTracking();
    clearTimeout(this.parseTimer);
    this.parseTimer = undefined;
    this.lastParsedText = '';
    this.parsePending = false;
    this.retryPollFn = null;
    this.notifiedRunId = null;
    this.notifiedJobIds.clear();
    this.onImportCompleteHandler = null;
    this.activeQueryClient.removeQueries({ queryKey: BATCH_URL_JOB_STATUS_ROOT });
    defaultQueryClient.removeQueries({ queryKey: BATCH_URL_JOB_STATUS_ROOT });
    this.activeQueryClient = defaultQueryClient;
    useBatchUrlImportStore.getState().resetState();
  }
}

const controller = new BatchUrlImportController();

import.meta.hot?.dispose(() => {
  controller.reset();
});

export function setBatchUrlText(text: string, api: ApiClient): void {
  controller.setText(text, api);
}

export function cancelPendingBatchUrlParse(): void {
  controller.cancelPendingParse();
}

export function flushPendingBatchUrlParse(api: ApiClient): void {
  controller.flushPendingParse(api);
}

export function registerBatchUrlCompleteHandler(
  handler: ((results: BatchUrlImportResults) => void) | undefined,
): () => void {
  return controller.registerCompleteHandler(handler);
}

export async function reattachActiveBatchUrlJob(
  api: ApiClient,
  queryClient: QueryClient = defaultQueryClient,
): Promise<void> {
  await controller.reattachActiveJob(api, queryClient);
}

export async function startBatchUrlImportRun(
  api: ApiClient,
  queryClient: QueryClient = defaultQueryClient,
): Promise<void> {
  await controller.startRun(api, queryClient);
}

export async function retryBatchUrlPoll(): Promise<void> {
  await controller.retryPoll();
}

export async function cancelBatchUrlImport(api: ApiClient): Promise<void> {
  await controller.cancel(api);
}

export function resetBatchUrlImport(): void {
  controller.reset();
}
