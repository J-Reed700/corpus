import { useCallback, useMemo } from 'react';

import { type QueryClient, useMutation, useMutationState, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { clearSettledMutations, hasPendingMutation, KEPT_FOR_SESSION } from '@/features/learning/api/mutationCache';
import { useCancelLearningGenerationJob } from '@/features/learning/curriculum/useLearningPlan';
import { learningQuizOverviewKey } from '@/features/learning/quizzes/quizKeys';
import { usePrepareQuizBank, useStartQuiz } from '@/features/learning/quizzes/useQuizzes';
import type {
  LearningPlanDto,
  LearningQuizMode,
  LearningQuizScopeDto,
  LearningQuizStatusDto,
} from '@/lib/bindings';
import { learningPlanKey } from '@/shared/queryKeys/learningQueryKeys';
import { unwrapApiResult as unwrap } from '@/types/api/result';

export const scopeKey = (scope: LearningQuizScopeDto) => `${scope.kind}:${scope.id ?? 'course'}`;

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : 'That did not work. Try again.';

function newOperationId(): string {
  return globalThis.crypto?.randomUUID?.() ?? `op-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

interface ScopeMutationVariables {
  opKey: string;
  operationId: string;
  formId: string;
}

const quizScopePrefix = (programId: string) =>
  ['learning', 'quiz-launcher', programId, 'scope'] as const;

const quizScopeMutationKey = (programId: string, scopeId: string) =>
  ['learning', 'quiz-launcher', programId, 'scope', scopeId] as const;

const quizPrepareAllMutationKey = (programId: string) =>
  ['learning', 'quiz-launcher', programId, 'prepare-all'] as const;

async function executeScopeMutation(
  client: QueryClient,
  programId: string,
  status: LearningQuizStatusDto,
  opKey: string,
  work: (ids: { operationId: string; formId: string }) => Promise<void>,
): Promise<void> {
  const scopeId = scopeKey(status.scope);
  const mutationKey = quizScopeMutationKey(programId, scopeId);
  if (hasPendingMutation(client, mutationKey)) return;

  // Reuse operation/form ids across explicit retries of the same failed action.
  const previous = client.getMutationCache().findAll({ mutationKey, exact: true });
  const last = previous.reduce<(typeof previous)[number] | undefined>(
    (best, item) => (!best || item.state.submittedAt >= best.state.submittedAt ? item : best),
    undefined,
  );
  const previousVars =
    last?.state.status === 'error'
      ? (last.state.variables as ScopeMutationVariables | undefined)
      : undefined;
  const reuse = previousVars?.opKey === opKey;
  const ids: ScopeMutationVariables = {
    opKey,
    operationId: reuse ? previousVars.operationId : newOperationId(),
    formId: reuse ? previousVars.formId : newOperationId(),
  };

  clearSettledMutations(client, mutationKey);
  const built = client.getMutationCache().build<void, unknown, ScopeMutationVariables, unknown>(
    client,
    {
      mutationKey,
      ...KEPT_FOR_SESSION,
      retry: false,
      mutationFn: async (vars) => work({ operationId: vars.operationId, formId: vars.formId }),
    },
  );
  try {
    await built.execute(ids);
  } catch {
    // Error state is preserved on the mutation in MutationCache.
  }
}

/**
 * Starting, resuming, retaking and preparing a quiz, shared by the overview
 * rows and the callouts. Per-scope busy flags, retry IDs, errors, and
 * Prepare-all loops live in TanStack Query's `MutationCache` so tab switches
 * preserve them without a Zustand store.
 */
export function useQuizLauncher(programId: string, onOpen: (formId: string) => void) {
  const api = useApi();
  const client = useQueryClient();
  const start = useStartQuiz();
  const prepare = usePrepareQuizBank();
  const cancelJob = useCancelLearningGenerationJob();

  const scopePrefix = useMemo(() => quizScopePrefix(programId), [programId]);
  const prepareAllKey = useMemo(() => quizPrepareAllMutationKey(programId), [programId]);

  const scopeEntries = useMutationState({
    filters: { mutationKey: scopePrefix },
    select: (item) => ({
      scopeId: item.options.mutationKey?.[4] as string | undefined,
      status: item.state.status,
      error: item.state.error,
      submittedAt: item.state.submittedAt,
    }),
  });

  const pendingPrepareAll = useMutationState({
    filters: { mutationKey: prepareAllKey, exact: true, status: 'pending' },
    select: (item) => item.state.status,
  });

  const { busyScopes, errorsByScope } = useMemo(() => {
    const busy: Record<string, boolean> = {};
    const latestByScope = new Map<string, (typeof scopeEntries)[number]>();
    for (const entry of scopeEntries) {
      if (!entry.scopeId) continue;
      if (entry.status === 'pending') {
        busy[entry.scopeId] = true;
      }
      const prev = latestByScope.get(entry.scopeId);
      if (!prev || entry.submittedAt >= prev.submittedAt) {
        latestByScope.set(entry.scopeId, entry);
      }
    }
    const errors: Record<string, string> = {};
    for (const [scopeId, entry] of latestByScope) {
      if (!busy[scopeId] && entry.status === 'error') {
        errors[scopeId] = errorMessage(entry.error);
      }
    }
    return { busyScopes: busy, errorsByScope: errors };
  }, [scopeEntries]);

  const prepareAllMutation = useMutation<void, unknown, LearningQuizStatusDto[]>({
    mutationKey: prepareAllKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async (statuses) => {
      for (const status of statuses) {
        const opKey = `prepare:${scopeKey(status.scope)}:false`;
        await executeScopeMutation(client, programId, status, opKey, async ({ operationId }) => {
          unwrap(
            await api.prepareLearningQuizBank({
              operationId,
              programId,
              scope: status.scope,
              topUp: false,
            }),
          );
          await Promise.all([
            client.invalidateQueries({ queryKey: learningQuizOverviewKey(programId) }),
            client.invalidateQueries({ queryKey: learningPlanKey(programId) }),
          ]);
        });
      }
    },
  });

  const begin = useCallback(
    (status: LearningQuizStatusDto, mode: LearningQuizMode, retakeOfFormId: string | null = null) =>
      executeScopeMutation(
        client,
        programId,
        status,
        `start:${scopeKey(status.scope)}:${mode}:${retakeOfFormId ?? 'new'}`,
        async ({ operationId, formId }) => {
          const form = await start.mutateAsync({
            operationId,
            formId,
            programId,
            scope: status.scope,
            mode,
            retakeOfFormId,
          });
          onOpen(form.id);
        },
      ),
    [client, onOpen, programId, start],
  );

  /** A new attempt beside the open one; the open one stays as it is, ungraded. */
  const startFresh = useCallback(
    (status: LearningQuizStatusDto) =>
      executeScopeMutation(
        client,
        programId,
        status,
        `start:${scopeKey(status.scope)}:graded:fresh`,
        async ({ operationId, formId }) => {
          const form = await start.mutateAsync({
            operationId,
            formId,
            programId,
            scope: status.scope,
            mode: 'graded',
            retakeOfFormId: status.latest?.formId ?? null,
          });
          onOpen(form.id);
        },
      ),
    [client, onOpen, programId, start],
  );

  const prepareBank = useCallback(
    (status: LearningQuizStatusDto, topUp = false) =>
      executeScopeMutation(
        client,
        programId,
        status,
        `prepare:${scopeKey(status.scope)}:${topUp}`,
        async ({ operationId }) => {
          await prepare.mutateAsync({
            operationId,
            programId,
            scope: status.scope,
            topUp,
          });
        },
      ),
    [client, prepare, programId],
  );

  const prepareAll = useCallback(
    async (statuses: LearningQuizStatusDto[]) => {
      if (hasPendingMutation(client, prepareAllKey)) return;
      clearSettledMutations(client, prepareAllKey);
      try {
        await prepareAllMutation.mutateAsync(statuses);
      } catch {
        // Per-scope errors are already recorded in MutationCache.
      }
    },
    [client, prepareAllKey, prepareAllMutation],
  );

  const cancelBank = useCallback(
    (status: LearningQuizStatusDto) =>
      executeScopeMutation(
        client,
        programId,
        status,
        `cancel:${scopeKey(status.scope)}:${status.preparingJobId ?? ''}`,
        async ({ operationId }) => {
          const jobId = status.preparingJobId;
          if (!jobId) return;
          const expectedRevision =
            client.getQueryData<LearningPlanDto>(learningPlanKey(programId))?.programRevision ?? 0;
          await cancelJob.mutateAsync({
            operationId,
            programId,
            jobId,
            expectedRevision,
            jobKind: 'quiz_bank',
          });
        },
      ),
    [cancelJob, client, programId],
  );

  const retakeOf = (status: LearningQuizStatusDto) => status.latest?.formId ?? status.best?.formId ?? null;

  return {
    begin,
    startFresh,
    prepareBank,
    prepareAll,
    cancelBank,
    preparingAll: pendingPrepareAll.length > 0,
    retake: (status: LearningQuizStatusDto, mode: LearningQuizMode = 'graded') => begin(status, mode, retakeOf(status)),
    resume: (status: LearningQuizStatusDto) => {
      if (status.activeFormId) onOpen(status.activeFormId);
    },
    isBusy: (status: LearningQuizStatusDto) => Boolean(busyScopes[scopeKey(status.scope)]),
    errorFor: (status: LearningQuizStatusDto) => errorsByScope[scopeKey(status.scope)],
  };
}

export type QuizLauncher = ReturnType<typeof useQuizLauncher>;
