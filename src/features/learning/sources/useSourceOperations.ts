import { useCallback, useMemo } from 'react';

import { useMutation, useMutationState, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  invalidateLearningSourceDependents,
  invalidateLearningSourcesAdded,
} from '@/features/learning/api/learningInvalidation';
import {
  clearSettledMutations,
  createClientUiState,
  hasPendingMutation,
  KEPT_FOR_SESSION,
} from '@/features/learning/api/mutationCache';
import { failureLine } from '@/features/learning/lessons/review/claimReviewCopy';
import type {
  AddLearningDocumentSourceRequestDto,
  AddLearningTextSourceRequestDto,
  AddLearningWebSourceRequestDto,
  AdoptLearningSourceVersionRequestDto,
  AttachEvidenceDto,
  AttachScopeDto,
  ClaimAttachProgressDto,
  ClaimAttachReportDto,
  LearningSourceWorkspaceDto,
  RefreshLearningSourceRequestDto,
  UpdateLearningSourcePolicyRequestDto,
  WaitingClaimsRecheckDto,
} from '@/lib/bindings';
import { isConflict, unwrap } from '@/lib/contracts/apiResult';
import { failureToError } from '@/lib/errors/errorHandling';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { learningSourcesKey } from '@/shared/queryKeys/learningQueryKeys';

export type SourceRetryOperation =
  | { kind: 'add-web'; fingerprint: string; request: AddLearningWebSourceRequestDto }
  | { kind: 'add-document'; fingerprint: string; request: AddLearningDocumentSourceRequestDto }
  | { kind: 'add-text'; fingerprint: string; request: AddLearningTextSourceRequestDto }
  | { kind: 'refresh'; fingerprint: string; request: RefreshLearningSourceRequestDto }
  | { kind: 'adopt'; fingerprint: string; request: AdoptLearningSourceVersionRequestDto }
  | { kind: 'policy'; fingerprint: string; request: UpdateLearningSourcePolicyRequestDto };

export type SourceRetryKind = SourceRetryOperation['kind'];

export type AttachSourceVariables = {
  expectedRevision: number;
  evidence: AttachEvidenceDto;
} & (
  | {
    claimId: string;
    scope: AttachScopeDto;
  }
  | { lesson: true }
);

interface ProgramSourceUiEntry {
  checkWaiting: boolean;
  recheckProgress: ClaimAttachProgressDto | null;
  dismissed: boolean;
  lastRecheck: WaitingClaimsRecheckDto | null;
}

const DEFAULT_PROGRAM_SOURCE_UI: ProgramSourceUiEntry = {
  checkWaiting: true,
  recheckProgress: null,
  dismissed: false,
  lastRecheck: null,
};

interface LessonAttachUiEntry {
  token: number;
  progress: ClaimAttachProgressDto | null;
}

const DEFAULT_LESSON_ATTACH_UI: LessonAttachUiEntry = {
  token: 0,
  progress: null,
};

const programSourceUi = createClientUiState<Record<string, ProgramSourceUiEntry>>(() => ({}));
const lessonAttachUi = createClientUiState<Record<string, LessonAttachUiEntry>>(() => ({}));

const sourceOperationMutationKey = (programId: string) =>
  ['learning', 'source-operation', programId] as const;

const lessonAttachMutationKey = (programId: string, lessonId: string) =>
  ['learning', 'lesson-attach', programId, lessonId] as const;

const lessonAttachUiKey = (programId: string, lessonId: string) => `${programId}:${lessonId}`;

interface SourceOperationVariables {
  item: SourceRetryOperation;
  checkWaiting: boolean;
}

interface SourceOperationResult {
  item: SourceRetryOperation;
  workspace: LearningSourceWorkspaceDto;
}

/**
 * Program-scoped source mutations (`add-*`, `refresh`, `adopt`, `policy`) backed
 * by TanStack Query's `MutationCache` so in-flight recheck progress, results,
 * and retryable errors survive unmount/remount without a Zustand store.
 */
export function useSourceProgramOperations(programId: string) {
  const api = useApi();
  const client = useQueryClient();
  const mutationKey = useMemo(() => sourceOperationMutationKey(programId), [programId]);

  const ui = programSourceUi.useSelector(
    client,
    useCallback((all) => all[programId] ?? DEFAULT_PROGRAM_SOURCE_UI, [programId]),
  );

  const patchUi = useCallback(
    (patch: Partial<ProgramSourceUiEntry>) => {
      programSourceUi.set(client, (all) => ({
        ...all,
        [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_SOURCE_UI), ...patch },
      }));
    },
    [client, programId],
  );

  const mutation = useMutation<SourceOperationResult, unknown, SourceOperationVariables>({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async ({ item, checkWaiting }) => {
      const onProgress = (update: ClaimAttachProgressDto) => {
        programSourceUi.set(client, (all) => ({
          ...all,
          [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_SOURCE_UI), recheckProgress: update },
        }));
      };
      const waitingCheck = { checkWaiting, onProgress };
      try {
        let workspace: LearningSourceWorkspaceDto;
        switch (item.kind) {
          case 'add-web':
            workspace = unwrap(await api.addLearningWebSource(item.request, waitingCheck));
            break;
          case 'add-document':
            workspace = unwrap(await api.addLearningDocumentSource(item.request, waitingCheck));
            break;
          case 'add-text':
            workspace = unwrap(await api.addLearningTextSource(item.request, waitingCheck));
            break;
          case 'refresh':
            workspace = unwrap(await api.refreshLearningSource(item.request));
            break;
          case 'adopt':
            workspace = unwrap(await api.adoptLearningSourceVersion(item.request));
            break;
          case 'policy':
            workspace = unwrap(await api.updateLearningSourcePolicy(item.request));
            break;
        }
        client.setQueryData(learningSourcesKey(workspace.programId), workspace);
        await invalidateLearningSourceDependents(client, workspace.programId);
        if (item.kind.startsWith('add-')) {
          programSourceUi.set(client, (all) => ({
            ...all,
            [programId]: {
              ...(all[programId] ?? DEFAULT_PROGRAM_SOURCE_UI),
              recheckProgress: null,
              lastRecheck: workspace.recheck,
            },
          }));
        }
        return { item, workspace };
      } finally {
        programSourceUi.set(client, (all) => ({
          ...all,
          [programId]: { ...(all[programId] ?? DEFAULT_PROGRAM_SOURCE_UI), recheckProgress: null },
        }));
      }
    },
  });

  const states = useMutationState({
    filters: { mutationKey, exact: true },
    select: (entry) => entry.state,
  });

  const busy = states.some((state) => state.status === 'pending');
  const latest = states.reduce<(typeof states)[number] | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
  const failed = !busy && latest?.status === 'error';
  const error = failed ? getErrorMessage(latest.error) : null;
  const conflict = failed ? isConflict(latest.error) : false;
  const latestVars = latest?.variables as SourceOperationVariables | undefined;
  const retryKind: SourceRetryKind | null = latestVars?.item.kind ?? null;
  const retryItem: SourceRetryOperation | null =
    failed && !conflict ? (latestVars?.item ?? null) : null;

  const setCheckWaiting = useCallback(
    (checkWaiting: boolean) => patchUi({ checkWaiting }),
    [patchUi],
  );

  const setDismissed = useCallback(
    (dismissed: boolean) => patchUi({ dismissed }),
    [patchUi],
  );

  const runOperation = useCallback(
    async (item: SourceRetryOperation): Promise<boolean> => {
      if (hasPendingMutation(client, mutationKey)) return false;
      const checkWaiting = (programSourceUi.get(client)[programId] ?? DEFAULT_PROGRAM_SOURCE_UI).checkWaiting;
      clearSettledMutations(client, mutationKey);
      patchUi({ dismissed: false, recheckProgress: null });
      try {
        await mutation.mutateAsync({ item, checkWaiting });
        return true;
      } catch {
        return false;
      }
    },
    [client, mutation, mutationKey, patchUi, programId],
  );

  const retryOperation = useCallback(async (): Promise<boolean> => {
    if (!retryItem) return false;
    return runOperation(retryItem);
  }, [retryItem, runOperation]);

  return {
    busy,
    checkWaiting: ui.checkWaiting,
    recheckProgress: ui.recheckProgress,
    recheck: ui.lastRecheck,
    error,
    conflict,
    retryKind,
    retryItem,
    dismissed: ui.dismissed,
    setCheckWaiting,
    setDismissed,
    runOperation,
    retryOperation,
  };
}

interface LessonAttachMutationVariables {
  token: number;
  variables: AttachSourceVariables;
  describeBanner?: (report: ClaimAttachReportDto) => string | null;
}

interface LessonAttachMutationResult {
  token: number;
  report: ClaimAttachReportDto;
  banner: string | null;
  attachError: string | null;
}

/**
 * Observes and clears lesson/claim source-attach status from TanStack Query's
 * `MutationCache` (used by `ClaimReviewScreen`, `AddSourceSheet`, `useAddSource`).
 */
export function useLessonAttachStatus(programId: string, lessonId: string) {
  const client = useQueryClient();
  const uiKey = lessonAttachUiKey(programId, lessonId);
  const mutationKey = useMemo(
    () => lessonAttachMutationKey(programId, lessonId),
    [lessonId, programId],
  );

  const ui = lessonAttachUi.useSelector(
    client,
    useCallback((all) => all[uiKey] ?? DEFAULT_LESSON_ATTACH_UI, [uiKey]),
  );

  const states = useMutationState({
    filters: { mutationKey, exact: true },
    select: (entry) => entry.state,
  });

  const pendingState = states.find((state) => state.status === 'pending');
  const backendPending = Boolean(pendingState);
  const pendingToken = (pendingState?.variables as LessonAttachMutationVariables | undefined)?.token;
  const isPending = backendPending && pendingToken === ui.token;

  const latest = states.reduce<(typeof states)[number] | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
  const latestVars = latest?.variables as LessonAttachMutationVariables | undefined;
  const latestMatchesToken = latestVars?.token === ui.token;
  const latestData =
    !isPending && latest?.status === 'success' && latestMatchesToken
      ? (latest.data as LessonAttachMutationResult | undefined)
      : undefined;
  const error =
    !isPending && latestMatchesToken
      ? latest?.status === 'error'
        ? latest.error instanceof Error
          ? latest.error.message
          : 'The source could not be added.'
        : (latestData?.attachError ?? null)
      : null;
  const completedBanner = !isPending && latestMatchesToken ? (latestData?.banner ?? null) : null;

  const clearBanner = useCallback(() => {
    clearSettledMutations(client, mutationKey);
  }, [client, mutationKey]);

  const cancel = useCallback(() => {
    lessonAttachUi.set(client, (all) => {
      const current = all[uiKey] ?? DEFAULT_LESSON_ATTACH_UI;
      return {
        ...all,
        [uiKey]: { token: current.token + 1, progress: null },
      };
    });
    clearSettledMutations(client, mutationKey);
  }, [client, mutationKey, uiKey]);

  return {
    isPending,
    backendPending,
    progress: isPending ? ui.progress : null,
    error,
    completedBanner,
    clearBanner,
    cancel,
  };
}

/** Runs `attachLearningLessonSource` / `attachLearningClaimEvidence` in `MutationCache`. */
export function useLessonAttachMutation(programId: string, lessonId: string) {
  const api = useApi();
  const client = useQueryClient();
  const uiKey = lessonAttachUiKey(programId, lessonId);
  const mutationKey = useMemo(
    () => lessonAttachMutationKey(programId, lessonId),
    [lessonId, programId],
  );

  const mutation = useMutation<LessonAttachMutationResult, Error, LessonAttachMutationVariables>({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async ({ token, variables, describeBanner }) => {
      const { expectedRevision, evidence } = variables;
      const onProgress = (update: ClaimAttachProgressDto) => {
        lessonAttachUi.set(client, (all) => {
          const current = all[uiKey] ?? DEFAULT_LESSON_ATTACH_UI;
          if (current.token !== token) return all;
          return { ...all, [uiKey]: { ...current, progress: update } };
        });
      };

      try {
        const result = 'lesson' in variables
          ? await api.attachLearningLessonSource({ programId, lessonId, expectedRevision, evidence }, onProgress)
          : await api.attachLearningClaimEvidence(
              {
                programId,
                lessonId,
                claimId: variables.claimId,
                expectedRevision,
                evidence,
                scope: variables.scope,
              },
              onProgress,
            );
        if (!result.ok) {
          throw failureToError(result);
        }
        const report = result.data;
        if (report.failure || !report.source) {
          const host =
            evidence.kind === 'attach_link'
              ? (() => {
                  try {
                    return new URL(evidence.url).hostname.replace(/^www\./, '');
                  } catch {
                    return null;
                  }
                })()
              : null;
          const attachError = report.failure
            ? failureLine(report.failure.kind, host, report.failure.message)
            : 'The source could not be added.';
          return { token, report, banner: null, attachError };
        }
        const banner = describeBanner ? describeBanner(report) : null;
        return { token, report, banner, attachError: null };
      } finally {
        lessonAttachUi.set(client, (all) => {
          const current = all[uiKey] ?? DEFAULT_LESSON_ATTACH_UI;
          if (current.token !== token) return all;
          return { ...all, [uiKey]: { ...current, progress: null } };
        });
        await invalidateLearningSourcesAdded(client, programId);
      }
    },
  });

  const runAttach = useCallback(
    async (
      variables: AttachSourceVariables,
      describeBanner?: (report: ClaimAttachReportDto) => string | null,
    ): Promise<ClaimAttachReportDto | null> => {
      if (hasPendingMutation(client, mutationKey)) return null;
      let token = 0;
      lessonAttachUi.set(client, (all) => {
        const current = all[uiKey] ?? DEFAULT_LESSON_ATTACH_UI;
        token = current.token + 1;
        return { ...all, [uiKey]: { token, progress: null } };
      });
      clearSettledMutations(client, mutationKey);
      const result = await mutation.mutateAsync({ token, variables, describeBanner });
      const activeToken = (lessonAttachUi.get(client)[uiKey] ?? DEFAULT_LESSON_ATTACH_UI).token;
      if (activeToken !== token) return null;
      return result.report;
    },
    [client, mutation, mutationKey, uiKey],
  );

  return { runAttach };
}
