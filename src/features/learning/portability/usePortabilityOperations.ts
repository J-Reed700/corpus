import { useCallback, useMemo } from 'react';

import { useMutation, useMutationState, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  clearSettledMutations,
  createClientUiState,
  hasPendingMutation,
  KEPT_FOR_SESSION,
} from '@/features/learning/api/mutationCache';
import {
  MOVE_EXPORT_DEFAULTS,
  packOptionsRequest,
  type PackExportOptionsValue,
} from '@/features/learning/portability/PackExportOptions';
import { failureMessage, nextRetryEntry, type RetryEntry } from '@/features/learning/portability/requestRetry';
import type {
  ExportAllLearningPacksRequestDto,
  ExportAllLearningPacksResultDto,
  ExportLearningPackRequestDto,
} from '@/lib/bindings';
import { LEARNING_PORTABILITY_ROOT, learningPortabilityKey } from '@/shared/queryKeys/learningQueryKeys';
import { unwrapApiResult as unwrap } from '@/types/api/result';

export {
  applyLearningPackImportWorkflow,
  IMPORT_APPLY_MUTATION_KEY,
  IMPORT_CANCEL_MUTATION_KEY,
  IMPORT_PREVIEW_MUTATION_KEY,
  promptChooseCourseFile,
  useImportCourseFlow,
  useImportCourseStatus,
  type ImportApplyResult,
  type ImportApplyVariables,
  type ImportFailure,
  type ImportPendingAction,
} from '@/features/learning/portability/useImportCourseFlow';

export type ExportAllOutcome = Extract<ExportAllLearningPacksResultDto, { outcome: 'exported' }>;
export type ExportAction = 'export' | 'saveAs';

export const EXPORT_ALL_MUTATION_KEY = ['learning', 'portability', 'export-all'] as const;
export const programExportMutationKey = (programId: string) =>
  ['learning', 'portability', 'program-export', programId] as const;

interface ExportAllUiState {
  options: PackExportOptionsValue;
  manualError: string;
  screenMounted: boolean;
  finishedWhileAway: boolean;
}

const exportAllUi = createClientUiState<ExportAllUiState>(() => ({
  options: MOVE_EXPORT_DEFAULTS,
  manualError: '',
  screenMounted: false,
  finishedWhileAway: false,
}));

export function useExportAllStatus() {
  const client = useQueryClient();
  const ui = exportAllUi.useSelector(client, (state) => state);
  const states = useMutationState({
    filters: { mutationKey: EXPORT_ALL_MUTATION_KEY, exact: true },
    select: (item) => item.state,
  });

  const pending = states.some((state) => state.status === 'pending');
  const latest = states.reduce<(typeof states)[number] | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
  const lastExported = states.reduce<ExportAllOutcome | null>((best, state) => {
    if (state.status !== 'success') return best;
    const data = state.data as ExportAllLearningPacksResultDto | undefined;
    return data?.outcome === 'exported' ? data : best;
  }, null);
  const mutationError =
    !pending && latest?.status === 'error'
      ? failureMessage(latest.error, 'The courses could not be exported.')
      : '';
  const error = ui.manualError || mutationError;
  const retryEntry =
    !pending && latest?.status === 'error'
      ? ((latest.variables as RetryEntry<ExportAllLearningPacksRequestDto> | undefined) ?? null)
      : null;

  const dismissBanner = useCallback(() => {
    exportAllUi.set(client, (cur) => ({ ...cur, finishedWhileAway: false }));
  }, [client]);

  return {
    options: ui.options,
    pending,
    result: lastExported,
    error,
    retryEntry,
    finishedWhileAway: ui.finishedWhileAway,
    dismissBanner,
  };
}

export function useExportAllCourses() {
  const api = useApi();
  const client = useQueryClient();
  const status = useExportAllStatus();

  const mutation = useMutation<
    ExportAllLearningPacksResultDto,
    unknown,
    RetryEntry<ExportAllLearningPacksRequestDto>
  >({
    mutationKey: EXPORT_ALL_MUTATION_KEY,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async (entry) => {
      try {
        const response = unwrap(await api.exportAllLearningPacks(entry.request));
        if (response.outcome === 'exported') {
          await client.invalidateQueries({ queryKey: LEARNING_PORTABILITY_ROOT });
          exportAllUi.set(client, (cur) => ({
            ...cur,
            manualError: '',
            finishedWhileAway: !cur.screenMounted,
          }));
        }
        return response;
      } catch (cause) {
        exportAllUi.set(client, (cur) => ({
          ...cur,
          finishedWhileAway: !cur.screenMounted,
        }));
        throw cause;
      }
    },
  });

  const setOptions = useCallback(
    (options: PackExportOptionsValue) => {
      exportAllUi.set(client, (cur) => ({ ...cur, options }));
    },
    [client],
  );

  const setError = useCallback(
    (manualError: string) => {
      exportAllUi.set(client, (cur) => ({ ...cur, manualError }));
    },
    [client],
  );

  const markMounted = useCallback(
    (mounted: boolean) => {
      exportAllUi.set(client, (cur) => ({
        ...cur,
        screenMounted: mounted,
        finishedWhileAway: mounted ? false : cur.finishedWhileAway,
      }));
    },
    [client],
  );

  const runExportAll = useCallback(
    async (explicitRetry?: RetryEntry<ExportAllLearningPacksRequestDto>) => {
      if (hasPendingMutation(client, EXPORT_ALL_MUTATION_KEY)) return;
      const options = exportAllUi.get(client).options;
      const entry =
        explicitRetry ??
        nextRetryEntry(
          status.retryEntry,
          { options: packOptionsRequest(options) },
          (id) => ({ operationId: id() }),
        );
      // The last finished export stays on screen until another one finishes.
      const cache = client.getMutationCache();
      const settled = cache.findAll({ mutationKey: EXPORT_ALL_MUTATION_KEY, exact: true });
      const lastExport = settled
        .filter((m) => (m.state.data as ExportAllLearningPacksResultDto | undefined)?.outcome === 'exported')
        .at(-1);
      for (const m of settled) {
        if (m !== lastExport) cache.remove(m);
      }
      exportAllUi.set(client, (cur) => ({ ...cur, manualError: '', finishedWhileAway: false }));
      try {
        await mutation.mutateAsync(entry);
      } catch {
        // Error state is preserved in MutationCache.
      }
    },
    [client, mutation, status.retryEntry],
  );

  return {
    ...status,
    setOptions,
    setError,
    markMounted,
    runExportAll,
  };
}

interface ProgramPortabilityUiEntry {
  options: PackExportOptionsValue;
  manualError: { message: string; retry?: ExportAction } | null;
  lastDestination: string;
}

const DEFAULT_PROGRAM_PORTABILITY_UI: ProgramPortabilityUiEntry = {
  options: MOVE_EXPORT_DEFAULTS,
  manualError: null,
  lastDestination: '',
};

const programPortabilityUi = createClientUiState<Record<string, ProgramPortabilityUiEntry>>(() => ({}));

interface ProgramExportVariables {
  action: ExportAction;
  entry: RetryEntry<ExportLearningPackRequestDto>;
}

interface ProgramExportResult {
  action: ExportAction;
  destinationPath: string | null;
  success: string;
}

export function useProgramPortabilityExport(programId: string) {
  const api = useApi();
  const client = useQueryClient();
  const mutationKey = useMemo(() => programExportMutationKey(programId), [programId]);

  const ui = programPortabilityUi.useSelector(
    client,
    useCallback((all) => all[programId] ?? DEFAULT_PROGRAM_PORTABILITY_UI, [programId]),
  );

  const patchUi = useCallback(
    (patch: Partial<ProgramPortabilityUiEntry>) => {
      programPortabilityUi.set(client, (all) => ({
        ...all,
        [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_PORTABILITY_UI), ...patch },
      }));
    },
    [client, programId],
  );

  const mutation = useMutation<ProgramExportResult, unknown, ProgramExportVariables>({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async ({ action, entry }) => {
      if (action === 'export') {
        const updated = unwrap(await api.exportLearningPack(entry.request));
        client.setQueryData(learningPortabilityKey(updated.programId), updated);
        await client.invalidateQueries({ queryKey: learningPortabilityKey(programId) });
        const path = updated.exports.at(0)?.destinationPath ?? null;
        if (path) {
          programPortabilityUi.set(client, (all) => ({
            ...all,
            [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_PORTABILITY_UI), lastDestination: path },
          }));
        }
        return {
          action,
          destinationPath: path,
          success: path ? `Course file saved to ${path}` : 'Course file saved.',
        };
      }
      const result = unwrap(await api.saveLearningPackAs(entry.request));
      await client.invalidateQueries({ queryKey: learningPortabilityKey(programId) });
      if (result.outcome === 'saved') {
        const path = result.export.destinationPath;
        programPortabilityUi.set(client, (all) => ({
          ...all,
          [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_PORTABILITY_UI), lastDestination: path },
        }));
        return {
          action,
          destinationPath: path,
          success: `Course file saved to ${path}`,
        };
      }
      return { action, destinationPath: null, success: '' };
    },
  });

  const states = useMutationState({
    filters: { mutationKey, exact: true },
    select: (item) => item.state,
  });

  const pendingState = states.find((state) => state.status === 'pending');
  const pendingAction: ExportAction | null =
    (pendingState?.variables as ProgramExportVariables | undefined)?.action ?? null;
  const latest = states.reduce<(typeof states)[number] | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
  const latestVars = latest?.variables as ProgramExportVariables | undefined;
  const mutationError: { message: string; retry?: ExportAction } | null =
    !pendingAction && latest?.status === 'error'
      ? {
          message: failureMessage(
            latest.error,
            latestVars?.action === 'saveAs'
              ? 'The course file could not be saved.'
              : 'The course file could not be created.',
          ),
          retry: latestVars?.action,
        }
      : null;
  const error = ui.manualError ?? mutationError;
  const success =
    !pendingAction && latest?.status === 'success'
      ? ((latest.data as ProgramExportResult | undefined)?.success ?? '')
      : '';
  const retryExport =
    !pendingAction && latest?.status === 'error' && latestVars?.action === 'export'
      ? latestVars.entry
      : null;
  const retrySaveAs =
    !pendingAction && latest?.status === 'error' && latestVars?.action === 'saveAs'
      ? latestVars.entry
      : null;

  const setOptions = useCallback(
    (options: PackExportOptionsValue) => patchUi({ options }),
    [patchUi],
  );

  const setError = useCallback(
    (manualError: { message: string; retry?: ExportAction } | null) => patchUi({ manualError }),
    [patchUi],
  );

  const runProgramExport = useCallback(
    async (action: ExportAction) => {
      if (hasPendingMutation(client, mutationKey)) return;
      const options = (programPortabilityUi.get(client)[programId] ?? DEFAULT_PROGRAM_PORTABILITY_UI).options;
      const previousRetry = action === 'export' ? retryExport : retrySaveAs;
      const entry = nextRetryEntry(
        previousRetry,
        { programId, options: packOptionsRequest(options) },
        (id) => ({ operationId: id() }),
      );
      clearSettledMutations(client, mutationKey);
      patchUi({ manualError: null });
      try {
        await mutation.mutateAsync({ action, entry });
      } catch {
        // Error and retry entry are preserved on the mutation in MutationCache.
      }
    },
    [client, mutation, mutationKey, patchUi, programId, retryExport, retrySaveAs],
  );

  return {
    options: ui.options,
    pendingAction,
    error,
    success,
    lastDestination: ui.lastDestination,
    retryExport,
    retrySaveAs,
    setOptions,
    setError,
    runProgramExport,
  };
}
