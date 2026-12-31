import { useCallback, useMemo } from 'react';

import { useMutation, useMutationState, useQuery, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { clearSettledMutations, hasPendingMutation, KEPT_FOR_SESSION } from '@/features/learning/api/mutationCache';
import type { CoursePlanViewDto } from '@/lib/bindings';
import { failureToError } from '@/lib/errors/errorHandling';
import { learningCoursePlanKey } from '@/shared/queryKeys/learningQueryKeys';
import type { ApiFailure } from '@/types/api/result';

const POLL_MS = 2_000;

function unwrap<T>(result: { ok: true; data: T } | ApiFailure): T {
  if (!result.ok) throw failureToError(result);
  return result.data;
}

/** The planned topics of a lesson, once the course has a plan. */
export function plannedTopicsOf(plan: CoursePlanViewDto | undefined, lessonId: string) {
  return plan?.state === 'planned' ? plan.entries.find((candidate) => candidate.topics.lessonId === lessonId) : undefined;
}

export function useCoursePlan(programId: string) {
  const api = useApi();
  return useQuery<CoursePlanViewDto>({
    queryKey: learningCoursePlanKey(programId),
    queryFn: async () => unwrap(await api.getLearningCoursePlan(programId)),
    enabled: Boolean(programId),
    refetchInterval: (query) => (query.state.data?.state === 'planning' ? POLL_MS : false),
    refetchIntervalInBackground: true,
    retry: false,
  });
}

function usePlanMutation<TRequest extends { programId: string }>(run: (request: TRequest) => Promise<{ ok: true; data: CoursePlanViewDto } | ApiFailure>) {
  const client = useQueryClient();
  return useMutation({
    retry: false,
    mutationFn: async (request: TRequest) => {
      try {
        const view = unwrap(await run(request));
        client.setQueryData(learningCoursePlanKey(view.programId), view);
        return view;
      } catch (error) {
        void client.invalidateQueries({ queryKey: learningCoursePlanKey(request.programId) });
        throw error;
      }
    },
  });
}

export function usePlanCourse() {
  const api = useApi();
  return usePlanMutation(api.planLearningCourse);
}

export function useEditCoursePlanEntry() {
  const api = useApi();
  return usePlanMutation(api.editLearningCoursePlanEntry);
}

export function useChangeCoursePlanEntries() {
  const api = useApi();
  return usePlanMutation(api.changeLearningCoursePlanEntries);
}

export function useUndoCoursePlanEntry() {
  const api = useApi();
  return usePlanMutation(api.undoLearningCoursePlanEntry);
}

export type TopicsFailure = { at: string | 'selection'; error: unknown };

type TopicsChangeVariables = {
  at: string | 'selection';
  action: () => Promise<unknown>;
};

export const topicsChangeMutationKey = (programId: string) =>
  ['learning', 'topics-change', programId] as const;

/**
 * Coordinates Review Topics mutations per course via TanStack Query's
 * `MutationCache` so pending and failure states survive tab/route switches.
 */
export function useTopicsChange(programId: string) {
  const client = useQueryClient();
  const mutationKey = useMemo(() => topicsChangeMutationKey(programId), [programId]);

  const mutation = useMutation<unknown, unknown, TopicsChangeVariables>({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async ({ action }) => action(),
  });

  const entries = useMutationState({
    filters: { mutationKey, exact: true },
    select: (item) => ({
      status: item.state.status,
      at: (item.state.variables as TopicsChangeVariables | undefined)?.at ?? null,
      error: item.state.error,
      submittedAt: item.state.submittedAt,
    }),
  });

  const pendingEntry = entries.find((item) => item.status === 'pending');
  const latestEntry = entries.reduce<(typeof entries)[number] | undefined>(
    (best, item) => (!best || item.submittedAt >= best.submittedAt ? item : best),
    undefined,
  );
  const pendingAt = pendingEntry?.at ?? null;
  const failure: TopicsFailure | null =
    !pendingAt && latestEntry?.status === 'error' && latestEntry.at !== null
      ? { at: latestEntry.at, error: latestEntry.error }
      : null;

  const runAction = useCallback(
    async (at: string | 'selection', action: () => Promise<unknown>): Promise<boolean> => {
      if (hasPendingMutation(client, mutationKey)) return false;
      clearSettledMutations(client, mutationKey);
      try {
        await mutation.mutateAsync({ at, action });
        return true;
      } catch {
        return false;
      }
    },
    [client, mutation, mutationKey],
  );

  const clearFailure = useCallback(() => {
    clearSettledMutations(client, mutationKey);
  }, [client, mutationKey]);

  return { pendingAt, failure, runAction, clearFailure };
}
