import { useCallback, useEffect, useMemo, useRef } from 'react';

import { useMutation, useMutationState, useQuery, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { clearSettledMutations, hasPendingMutation, KEPT_FOR_SESSION } from '@/features/learning/api/mutationCache';
import type {
  LearningLessonAuditDto,
  LearningLessonAuditResultDto,
  LearningPlanDto,
  LearningVerifierAuditDto,
} from '@/lib/bindings';
import {
  learningClaimReviewKey,
  learningLessonAuditKey,
  learningPlanKey,
  learningProgramKey,
  learningVerifierAuditKey,
} from '@/shared/queryKeys/learningQueryKeys';
import type { ApiResult } from '@/types';

function unwrap<T>(result: ApiResult<T>): T {
  if (!result.ok) throw new Error(result.error);
  return result.data;
}

export const lessonAuditMutationKey = (programId: string, lessonId: string) =>
  ['learning', 'lesson-audit', programId, lessonId] as const;

/** The course's opt-in to the Verifier audit, with what consent it needs (§14.2). */
export function useProgramVerifierAudit(programId: string, enabled = true) {
  const api = useApi();
  return useQuery<LearningVerifierAuditDto>({
    queryKey: learningVerifierAuditKey(programId),
    queryFn: async () => unwrap(await api.getLearningProgramVerifierAudit(programId)),
    enabled: enabled && Boolean(programId),
    retry: false,
  });
}

export function useSetProgramVerifierAudit(programId: string) {
  const api = useApi();
  const client = useQueryClient();
  return useMutation<LearningVerifierAuditDto, Error, { on: boolean; webSearch: boolean; consentConfirmed: boolean }>({
    retry: false,
    mutationFn: async ({ on, webSearch, consentConfirmed }) =>
      unwrap(await api.setLearningProgramVerifierAudit(programId, on, webSearch, consentConfirmed)),
    onSuccess: (audit) => client.setQueryData(learningVerifierAuditKey(programId), audit),
  });
}

/** The lesson's latest audit: batches, tokens, the last error. Null before any. */
export function useLessonAudit(programId: string, lessonId: string, enabled = true) {
  const api = useApi();
  const client = useQueryClient();
  const mutationKey = useMemo(() => lessonAuditMutationKey(programId, lessonId), [lessonId, programId]);
  const pendingAudits = useMutationState({
    filters: { mutationKey, exact: true, status: 'pending' },
    select: (item) => item.state.status,
  });
  const auditPending = pendingAudits.length > 0;

  const query = useQuery<LearningLessonAuditDto | null>({
    queryKey: learningLessonAuditKey(programId, lessonId),
    queryFn: async () => unwrap(await api.getLearningLessonAudit(programId, lessonId)),
    enabled: enabled && Boolean(programId && lessonId),
    staleTime: 15_000,
    refetchInterval: (current) => {
      if (current.state.data?.state === 'running' || auditPending) return 2_000;
      const plan = client.getQueryData<LearningPlanDto>(learningPlanKey(programId));
      const activeJob = plan?.jobs?.some(
        (job) =>
          (job.status === 'pending' || job.status === 'running') &&
          job.kind === 'lesson_preparation' &&
          Boolean(job.lessonIds?.includes(lessonId)),
      );
      return activeJob ? 2_000 : false;
    },
    retry: false,
  });

  const prevStateRef = useRef<LearningLessonAuditDto['state'] | undefined>(undefined);
  const currentState = query.data?.state;
  useEffect(() => {
    if (prevStateRef.current === 'running' && currentState && currentState !== 'running') {
      void Promise.all([
        client.invalidateQueries({ queryKey: learningClaimReviewKey(programId, lessonId) }),
        client.invalidateQueries({ queryKey: learningVerifierAuditKey(programId) }),
        client.invalidateQueries({ queryKey: learningPlanKey(programId) }),
        client.invalidateQueries({ queryKey: learningProgramKey(programId) }),
      ]);
    }
    prevStateRef.current = currentState;
  }, [client, currentState, lessonId, programId]);

  return query;
}

/** "Audit this lesson now" on a ready lesson; a dispute sends it back to Needs review. */
export function useAuditLessonNow(programId: string, lessonId: string) {
  const api = useApi();
  const client = useQueryClient();
  const mutationKey = useMemo(() => lessonAuditMutationKey(programId, lessonId), [lessonId, programId]);

  const mutation = useMutation<LearningLessonAuditResultDto, Error, void>({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async () => {
      try {
        const result = await api.auditLearningLessonNow(programId, lessonId, crypto.randomUUID());
        if (!result.ok) throw new Error(result.error);
        return result.data;
      } finally {
        await Promise.all([
          client.invalidateQueries({ queryKey: learningLessonAuditKey(programId, lessonId) }),
          client.invalidateQueries({ queryKey: learningClaimReviewKey(programId, lessonId) }),
          client.invalidateQueries({ queryKey: learningVerifierAuditKey(programId) }),
          client.invalidateQueries({ queryKey: learningPlanKey(programId) }),
          client.invalidateQueries({ queryKey: learningProgramKey(programId) }),
        ]);
      }
    },
  });

  const states = useMutationState({
    filters: { mutationKey, exact: true },
    select: (item) => item.state,
  });

  const isPending = states.some((state) => state.status === 'pending');
  const latest = states.reduce<(typeof states)[number] | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
  const data =
    !isPending && latest?.status === 'success'
      ? (latest.data as LearningLessonAuditResultDto)
      : undefined;
  const error =
    !isPending && latest?.status === 'error'
      ? latest.error instanceof Error
        ? latest.error
        : new Error('Audit failed.')
      : null;

  const mutateAsync = useCallback(async (): Promise<LearningLessonAuditResultDto | null> => {
    if (hasPendingMutation(client, mutationKey)) return null;
    clearSettledMutations(client, mutationKey);
    try {
      return await mutation.mutateAsync();
    } catch {
      return null;
    }
  }, [client, mutation, mutationKey]);

  const mutate = useCallback(() => {
    void mutateAsync();
  }, [mutateAsync]);

  const reset = useCallback(() => {
    clearSettledMutations(client, mutationKey);
  }, [client, mutationKey]);

  return { isPending, data, error, mutate, mutateAsync, reset };
}
