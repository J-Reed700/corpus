import { useCallback } from 'react';

import { type QueryClient, useMutationState, useQueryClient } from '@tanstack/react-query';
import { open } from '@tauri-apps/plugin-dialog';

import { useApi } from '@/contexts/ApiContext';
import { refreshLearningProgramAfterImport } from '@/features/learning/api/learningInvalidation';
import {
  clearSettledMutations,
  createClientUiState,
  hasPendingMutation,
  KEPT_FOR_SESSION,
} from '@/features/learning/api/mutationCache';
import { DEFAULT_CONFLICT_POLICY } from '@/features/learning/portability/conflictPolicies';
import { failureMessage, nextRetryEntry, type RetryEntry } from '@/features/learning/portability/requestRetry';
import type { ApiClient } from '@/lib/api/api';
import type {
  ApplyLearningPackImportRequestDto,
  CancelLearningPackImportPreviewRequestDto,
  LearningPackConflictPolicy,
  LearningPackImportPreviewDto,
  PreviewLearningPackImportRequestDto,
} from '@/lib/bindings';
import { flushPendingSaves } from '@/lib/lifecycle/pendingSaves';
import { learningPortabilityKey } from '@/shared/queryKeys/learningQueryKeys';
import { unwrapApiResult as unwrap } from '@/types/api/result';

export type ImportFailure = { message: string; retry?: 'preview' | 'apply' };
export type ImportPendingAction = 'choosing' | 'preview' | 'apply' | 'cancel' | null;

export const IMPORT_PREVIEW_MUTATION_KEY = ['learning', 'portability', 'import-preview'] as const;
export const IMPORT_CANCEL_MUTATION_KEY = ['learning', 'portability', 'import-cancel'] as const;
export const IMPORT_APPLY_MUTATION_KEY = ['learning', 'portability', 'import-apply'] as const;

/** Prompt user to choose a course file (.sourcework-learning). */
export async function promptChooseCourseFile(): Promise<string | null> {
  const chosen = await open({
    multiple: false,
    directory: false,
    title: 'Choose a course file',
    filters: [{ name: 'Sourcework course', extensions: ['sourcework-learning', 'lattice-learning'] }],
  });
  if (!chosen || Array.isArray(chosen)) return null;
  return chosen;
}

interface ImportFlowUiState {
  /**
   * The preview on screen. It is what the learner last did with one, not the
   * last mutation that returned one: closing the file picker leaves it, while
   * cancelling or dismissing takes it away.
   */
  preview: LearningPackImportPreviewDto | null;
  /** The last finished import, until it is dismissed. */
  lastImported: { programId: string; title: string } | null;
  /** Goes up with every finished import, so each one is acted on once. */
  importSeq: number;
  scope: string | null;
  applyConfirm: boolean;
  mountedCount: number;
  finishedWhileAway: boolean;
  phase: 'choosing' | 'preview' | null;
  retryCancel: RetryEntry<CancelLearningPackImportPreviewRequestDto> | null;
}

const importFlowUi = createClientUiState<ImportFlowUiState>(() => ({
  preview: null,
  lastImported: null,
  importSeq: 0,
  scope: null,
  applyConfirm: false,
  mountedCount: 0,
  finishedWhileAway: false,
  phase: null,
  retryCancel: null,
}));

interface ImportPreviewVariables {
  scope: string;
  retryEntry?: RetryEntry<PreviewLearningPackImportRequestDto> | null;
}

interface ImportPreviewResult {
  scope: string;
  preview: LearningPackImportPreviewDto | null;
  cancelledOnly?: boolean;
}

interface ImportCancelVariables {
  scope: string;
  entry: RetryEntry<CancelLearningPackImportPreviewRequestDto>;
}

interface ImportCancelResult {
  scope: string;
  notice: string;
}

export interface ImportApplyVariables {
  scope: string;
  entry: RetryEntry<ApplyLearningPackImportRequestDto>;
  incomingTitle: string;
}

export interface ImportApplyResult {
  scope: string;
  programId: string;
  title: string;
  preview: LearningPackImportPreviewDto;
  notice: string;
}

/** Forgets how earlier steps ended: the step about to run says how it went. */
function clearSettledImportSteps(client: QueryClient): void {
  clearSettledMutations(client, IMPORT_PREVIEW_MUTATION_KEY);
  clearSettledMutations(client, IMPORT_CANCEL_MUTATION_KEY);
  clearSettledMutations(client, IMPORT_APPLY_MUTATION_KEY);
}

function isImportBusy(client: QueryClient): boolean {
  return (
    hasPendingMutation(client, IMPORT_PREVIEW_MUTATION_KEY) ||
    hasPendingMutation(client, IMPORT_CANCEL_MUTATION_KEY) ||
    hasPendingMutation(client, IMPORT_APPLY_MUTATION_KEY)
  );
}

/**
 * Executes the apply-import workflow directly in TanStack Query's
 * `MutationCache`, flushing pending saves and refreshing affected workspaces.
 */
export async function applyLearningPackImportWorkflow(
  api: ApiClient,
  client: QueryClient,
  targetPreview: LearningPackImportPreviewDto,
  options?: { scope?: string; existingRetry?: RetryEntry<ApplyLearningPackImportRequestDto> | null },
): Promise<{ programId: string; title: string } | null> {
  if (!targetPreview.canApply || isImportBusy(client)) return null;
  const scope = options?.scope ?? importFlowUi.get(client).scope ?? 'standalone';
  const entry = nextRetryEntry(
    options?.existingRetry ?? null,
    { previewId: targetPreview.id, expectedRootSha256: targetPreview.manifest.rootSha256 },
    (id) => ({ operationId: id() }),
  );
  clearSettledImportSteps(client);
  importFlowUi.set(client, (cur) => ({ ...cur, scope, finishedWhileAway: false }));

  const built = client.getMutationCache().build<ImportApplyResult, unknown, ImportApplyVariables, unknown>(
    client,
    {
      mutationKey: IMPORT_APPLY_MUTATION_KEY,
      ...KEPT_FOR_SESSION,
      retry: false,
      mutationFn: async (vars) => {
        if (!(await flushPendingSaves())) {
          throw new Error(
            'Your work could not be saved before importing. Resolve the save error and retry the import.',
          );
        }
        const updated = unwrap(await api.applyLearningPackImport(vars.entry.request));
        client.setQueryData(learningPortabilityKey(updated.programId), updated);
        await refreshLearningProgramAfterImport(client, updated.programId);
        const appliedPreview =
          updated.importPreviews.find((item) => item.id === targetPreview.id) ??
          ({ ...targetPreview, status: 'applied' } as LearningPackImportPreviewDto);
        return {
          scope: vars.scope,
          programId: updated.programId,
          title: vars.incomingTitle,
          preview: appliedPreview,
          notice: `“${vars.incomingTitle}” is ready on this computer.`,
        };
      },
    },
  );

  try {
    const result = await built.execute({
      scope,
      entry,
      incomingTitle: targetPreview.incomingProgramTitle,
    });
    const imported = { programId: result.programId, title: result.title };
    importFlowUi.set(client, (cur) => ({
      ...cur,
      preview: result.preview,
      lastImported: imported,
      importSeq: cur.importSeq + 1,
    }));
    return imported;
  } catch {
    return null;
  } finally {
    // Update UI only after MutationCache has transitioned to success/error so
    // the confirmation dialog never closes before the completion notice or error is ready.
    importFlowUi.set(client, (cur) => ({
      ...cur,
      applyConfirm: false,
      retryCancel: null,
      finishedWhileAway: cur.mountedCount === 0,
    }));
  }
}

export function useImportCourseStatus() {
  const client = useQueryClient();
  const ui = importFlowUi.useSelector(client, (state) => state);

  const previewStates = useMutationState({
    filters: { mutationKey: IMPORT_PREVIEW_MUTATION_KEY, exact: true },
    select: (item) => item.state,
  });
  const cancelStates = useMutationState({
    filters: { mutationKey: IMPORT_CANCEL_MUTATION_KEY, exact: true },
    select: (item) => item.state,
  });
  const applyStates = useMutationState({
    filters: { mutationKey: IMPORT_APPLY_MUTATION_KEY, exact: true },
    select: (item) => item.state,
  });

  const pendingAction: ImportPendingAction = applyStates.some((s) => s.status === 'pending')
    ? 'apply'
    : cancelStates.some((s) => s.status === 'pending')
      ? 'cancel'
      : previewStates.some((s) => s.status === 'pending')
        ? (ui.phase ?? 'preview')
        : null;

  type Tagged =
    | { kind: 'preview'; state: (typeof previewStates)[number] }
    | { kind: 'cancel'; state: (typeof cancelStates)[number] }
    | { kind: 'apply'; state: (typeof applyStates)[number] };

  const all: Tagged[] = [
    ...previewStates.map((state): Tagged => ({ kind: 'preview', state })),
    ...cancelStates.map((state): Tagged => ({ kind: 'cancel', state })),
    ...applyStates.map((state): Tagged => ({ kind: 'apply', state })),
  ].sort((a, b) => a.state.submittedAt - b.state.submittedAt);

  const latest = all[all.length - 1];

  let failure: ImportFailure | null = null;
  let retryPreview: RetryEntry<PreviewLearningPackImportRequestDto> | null = null;
  let retryApply: RetryEntry<ApplyLearningPackImportRequestDto> | null = null;

  if (!pendingAction && latest?.state.status === 'error') {
    if (latest.kind === 'preview') {
      const vars = latest.state.variables as ImportPreviewVariables | undefined;
      retryPreview = vars?.retryEntry ?? null;
      failure = {
        message: failureMessage(latest.state.error, 'The selected file could not be previewed.'),
        retry: retryPreview ? 'preview' : undefined,
      };
    } else if (latest.kind === 'cancel') {
      failure = {
        message: failureMessage(latest.state.error, 'The preview could not be cancelled.'),
      };
    } else {
      const vars = latest.state.variables as ImportApplyVariables | undefined;
      retryApply = vars?.entry ?? null;
      failure = {
        message: failureMessage(latest.state.error, 'The import could not be applied.'),
        retry: retryApply ? 'apply' : undefined,
      };
    }
  }

  let notice = '';
  if (!pendingAction && latest?.state.status === 'success') {
    if (latest.kind === 'cancel') {
      notice = (latest.state.data as ImportCancelResult | undefined)?.notice ?? '';
    } else if (latest.kind === 'apply') {
      notice = (latest.state.data as ImportApplyResult | undefined)?.notice ?? '';
    }
  }

  const dismissBanner = useCallback(() => {
    importFlowUi.set(client, (cur) => ({ ...cur, finishedWhileAway: false }));
  }, [client]);

  return {
    scope: ui.scope,
    pendingAction,
    preview: ui.preview,
    applyConfirm: ui.applyConfirm,
    failure,
    notice,
    retryPreview,
    retryApply,
    lastImported: ui.lastImported,
    importSeq: ui.importSeq,
    mountedCount: ui.mountedCount,
    finishedWhileAway: ui.finishedWhileAway,
    dismissBanner,
  };
}

export function useImportCourseFlow() {
  const api = useApi();
  const client = useQueryClient();
  const status = useImportCourseStatus();

  const markMounted = useCallback(
    (mounted: boolean) => {
      importFlowUi.set(client, (cur) => ({
        ...cur,
        mountedCount: Math.max(0, cur.mountedCount + (mounted ? 1 : -1)),
        finishedWhileAway: mounted ? false : cur.finishedWhileAway,
      }));
    },
    [client],
  );

  const dismissFeedback = useCallback(() => {
    if (isImportBusy(client)) return;
    clearSettledImportSteps(client);
    importFlowUi.set(client, (cur) => ({
      ...cur,
      finishedWhileAway: false,
      lastImported: null,
      preview: cur.preview?.status === 'applied' ? null : cur.preview,
    }));
  }, [client]);

  const setApplyConfirm = useCallback(
    (applyConfirm: boolean) => {
      importFlowUi.set(client, (cur) => ({ ...cur, applyConfirm }));
    },
    [client],
  );

  const runPreviewMutation = useCallback(
    async (
      scope: string,
      work: (setRetryEntry: (entry: RetryEntry<PreviewLearningPackImportRequestDto>) => void) => Promise<ImportPreviewResult>,
    ) => {
      if (isImportBusy(client)) return;
      const vars: ImportPreviewVariables = { scope, retryEntry: null };
      const built = client.getMutationCache().build<ImportPreviewResult, unknown, ImportPreviewVariables, unknown>(
        client,
        {
          mutationKey: IMPORT_PREVIEW_MUTATION_KEY,
          ...KEPT_FOR_SESSION,
          retry: false,
          mutationFn: async (currentVars) => {
            try {
              const result = await work((entry) => {
                currentVars.retryEntry = entry;
              });
              if (!result.cancelledOnly) {
                importFlowUi.set(client, (cur) => ({ ...cur, preview: result.preview }));
              }
              return result;
            } finally {
              importFlowUi.set(client, (cur) => ({ ...cur, phase: null }));
            }
          },
        },
        {
          context: undefined,
          data: undefined,
          error: null,
          failureCount: 0,
          failureReason: null,
          isPaused: false,
          status: 'pending',
          submittedAt: Date.now(),
          variables: vars,
        },
      );
      // After the new step is in the cache as pending, so the flow never looks idle in between.
      clearSettledImportSteps(client);
      try {
        await built.execute(vars);
      } catch {
        // Error and retryEntry are preserved on the mutation in MutationCache.
      }
    },
    [client],
  );

  const chooseAndPreview = useCallback(
    async (scope = 'standalone') => {
      if (isImportBusy(client)) return;
      const currentScope = importFlowUi.get(client).scope;
      const scopeChanged = currentScope !== null && currentScope !== scope;
      importFlowUi.set(client, (cur) => ({
        ...cur,
        scope,
        applyConfirm: false,
        phase: 'choosing',
        retryCancel: null,
        ...(scopeChanged ? { preview: null, lastImported: null } : {}),
      }));

      await runPreviewMutation(scope, async (setRetryEntry) => {
        const chosen = await promptChooseCourseFile();
        if (!chosen) {
          return { scope, preview: null, cancelledOnly: true };
        }
        const entry = nextRetryEntry(
          status.retryPreview,
          { sourcePath: chosen, conflictPolicy: DEFAULT_CONFLICT_POLICY },
          (id) => ({ operationId: id(), previewId: id() }),
        );
        setRetryEntry(entry);
        importFlowUi.set(client, (cur) => ({ ...cur, phase: 'preview' }));
        const updated = unwrap(await api.previewLearningPackImport(entry.request));
        client.setQueryData(learningPortabilityKey(updated.programId), updated);
        const preview =
          updated.importPreviews.find((item) => item.id === entry.request.previewId) ??
          updated.importPreviews[0] ??
          null;
        return { scope, preview };
      });
    },
    [api, client, runPreviewMutation, status.retryPreview],
  );

  const retryPreview = useCallback(async () => {
    if (isImportBusy(client) || !status.retryPreview) return;
    const entry = status.retryPreview;
    const scope = importFlowUi.get(client).scope ?? 'standalone';
    importFlowUi.set(client, (cur) => ({ ...cur, applyConfirm: false, phase: 'preview' }));
    await runPreviewMutation(scope, async (setRetryEntry) => {
      setRetryEntry(entry);
      const updated = unwrap(await api.previewLearningPackImport(entry.request));
      client.setQueryData(learningPortabilityKey(updated.programId), updated);
      const preview =
        updated.importPreviews.find((item) => item.id === entry.request.previewId) ??
        updated.importPreviews[0] ??
        null;
      return { scope, preview };
    });
  }, [api, client, runPreviewMutation, status.retryPreview]);

  const choosePolicy = useCallback(
    async (policy: LearningPackConflictPolicy) => {
      const targetPreview = status.preview;
      if (!targetPreview || isImportBusy(client)) return;
      const scope = importFlowUi.get(client).scope ?? 'standalone';
      importFlowUi.set(client, (cur) => ({ ...cur, applyConfirm: false, phase: 'preview' }));
      await runPreviewMutation(scope, async (setRetryEntry) => {
        let current = targetPreview;
        if (current.status === 'pending') {
          const cancelEntry = nextRetryEntry(
            importFlowUi.get(client).retryCancel,
            { previewId: current.id },
            (id) => ({ operationId: id() }),
          );
          try {
            const cancelledWorkspace = unwrap(
              await api.cancelLearningPackImportPreview(cancelEntry.request),
            );
            importFlowUi.set(client, (cur) => ({ ...cur, retryCancel: null }));
            client.setQueryData(learningPortabilityKey(cancelledWorkspace.programId), cancelledWorkspace);
            current =
              cancelledWorkspace.importPreviews.find((item) => item.id === current.id) ?? {
                ...current,
                status: 'cancelled',
              };
            const cancelled = current;
            importFlowUi.set(client, (cur) => ({ ...cur, preview: cancelled }));
          } catch (cause) {
            importFlowUi.set(client, (cur) => ({ ...cur, retryCancel: cancelEntry }));
            throw new Error(failureMessage(cause, 'The preview could not be cancelled.'));
          }
        }
        const entry = nextRetryEntry(
          null,
          { sourcePath: current.sourcePath, conflictPolicy: policy },
          (id) => ({ operationId: id(), previewId: id() }),
        );
        setRetryEntry(entry);
        const updated = unwrap(await api.previewLearningPackImport(entry.request));
        client.setQueryData(learningPortabilityKey(updated.programId), updated);
        const preview =
          updated.importPreviews.find((item) => item.id === entry.request.previewId) ??
          updated.importPreviews[0] ??
          null;
        return { scope, preview };
      });
    },
    [api, client, runPreviewMutation, status.preview],
  );

  const abandonPreview = useCallback(async () => {
    const targetPreview = status.preview;
    if (!targetPreview || isImportBusy(client)) return;
    const scope = importFlowUi.get(client).scope ?? 'standalone';
    importFlowUi.set(client, (cur) => ({ ...cur, applyConfirm: false }));
    const entry = nextRetryEntry(
      importFlowUi.get(client).retryCancel,
      { previewId: targetPreview.id },
      (id) => ({ operationId: id() }),
    );
    clearSettledImportSteps(client);
    const built = client.getMutationCache().build<ImportCancelResult, unknown, ImportCancelVariables, unknown>(
      client,
      {
        mutationKey: IMPORT_CANCEL_MUTATION_KEY,
        ...KEPT_FOR_SESSION,
        retry: false,
        mutationFn: async (vars) => {
          try {
            const updated = unwrap(await api.cancelLearningPackImportPreview(vars.entry.request));
            importFlowUi.set(client, (cur) => ({ ...cur, preview: null, retryCancel: null }));
            client.setQueryData(learningPortabilityKey(updated.programId), updated);
            return { scope: vars.scope, notice: 'Preview cancelled. Nothing was imported.' };
          } catch (cause) {
            importFlowUi.set(client, (cur) => ({ ...cur, retryCancel: vars.entry }));
            throw cause;
          }
        },
      },
    );
    try {
      await built.execute({ scope, entry });
    } catch {
      // Error is preserved on the mutation in MutationCache.
    }
  }, [api, client, status.preview]);

  const applyImport = useCallback(async () => {
    if (!status.preview) return null;
    return applyLearningPackImportWorkflow(api, client, status.preview, {
      scope: importFlowUi.get(client).scope ?? 'standalone',
      existingRetry: status.retryApply,
    });
  }, [api, client, status.preview, status.retryApply]);

  return {
    ...status,
    markMounted,
    dismissFeedback,
    setApplyConfirm,
    chooseAndPreview,
    retryPreview,
    choosePolicy,
    abandonPreview,
    applyImport,
  };
}
