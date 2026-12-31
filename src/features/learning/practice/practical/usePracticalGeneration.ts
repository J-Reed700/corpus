import { useCallback, useMemo } from 'react';

import { useMutation, useMutationState, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { invalidateLearningSourcesAdded } from '@/features/learning/api/learningInvalidation';
import { clearSettledMutations, hasPendingMutation, KEPT_FOR_SESSION } from '@/features/learning/api/mutationCache';
import type {
  GenerateLearningPracticalActivityRequestDto,
  LearningPracticalActivityKind,
  LearningPracticalWorkspaceDto,
} from '@/lib/bindings';
import { unwrap } from '@/lib/contracts/apiResult';
import { learningPracticalWorkspaceKey } from '@/shared/queryKeys/learningQueryKeys';

export type PracticalGenerationStatus = 'running' | 'failed' | 'succeeded';

export interface PracticalGenerationEntry {
  programId: string;
  lessonId: string;
  status: PracticalGenerationStatus;
  kind: LearningPracticalActivityKind;
  role: string | null;
  company: string | null;
  activityId: string;
  error: unknown;
}

export const practicalGenerationMutationKey = (programId: string, lessonId: string) =>
  ['learning', 'practical-generation', programId, lessonId] as const;

/**
 * Generates a practical activity via TanStack Query's `MutationCache` so
 * running, failed, and succeeded states survive tab/route switches without
 * duplicating server DTOs in Zustand.
 */
export function usePracticalGeneration(programId: string, lessonId: string | null) {
  const api = useApi();
  const client = useQueryClient();
  const mutationKey = useMemo(
    () => practicalGenerationMutationKey(programId, lessonId ?? ''),
    [lessonId, programId],
  );

  const mutation = useMutation<
    LearningPracticalWorkspaceDto,
    unknown,
    GenerateLearningPracticalActivityRequestDto
  >({
    mutationKey,
    ...KEPT_FOR_SESSION,
    retry: false,
    mutationFn: async (request) => {
      try {
        const data = unwrap(await api.generateLearningPracticalActivity(request));
        client.setQueryData(learningPracticalWorkspaceKey(request.programId), data);
        void client.invalidateQueries({
          queryKey: learningPracticalWorkspaceKey(request.programId),
          refetchType: 'none',
        });
        return data;
      } finally {
        // Research can save useful evidence even when a later model call fails.
        if (request.kind === 'interview') {
          void invalidateLearningSourcesAdded(client, request.programId);
        }
      }
    },
  });

  const states = useMutationState({
    filters: { mutationKey, exact: true },
    select: (item) => item.state,
  });

  const latest = lessonId
    ? states.reduce<(typeof states)[number] | undefined>(
        (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
        undefined,
      )
    : undefined;

  const generation: PracticalGenerationEntry | undefined = useMemo(() => {
    if (!lessonId || !latest || latest.status === 'idle') return undefined;
    const request = latest.variables as GenerateLearningPracticalActivityRequestDto | undefined;
    if (!request) return undefined;
    const status: PracticalGenerationStatus =
      latest.status === 'pending'
        ? 'running'
        : latest.status === 'error'
          ? 'failed'
          : 'succeeded';
    return {
      programId: request.programId,
      lessonId: request.lessonId,
      status,
      kind: request.kind,
      role: request.interviewTarget?.targetRole ?? null,
      company: request.interviewTarget?.companyName ?? null,
      activityId: request.activityId,
      error: latest.status === 'error' ? latest.error : null,
    };
  }, [latest, lessonId]);

  const startGeneration = useCallback(
    async (request: GenerateLearningPracticalActivityRequestDto): Promise<LearningPracticalWorkspaceDto> => {
      const targetKey = practicalGenerationMutationKey(request.programId, request.lessonId);
      if (hasPendingMutation(client, targetKey)) {
        throw new Error('An activity is already being prepared for this lesson.');
      }
      clearSettledMutations(client, targetKey);
      return mutation.mutateAsync(request);
    },
    [client, mutation],
  );

  const dismissGeneration = useCallback(() => {
    if (!lessonId) return;
    clearSettledMutations(client, mutationKey);
  }, [client, lessonId, mutationKey]);

  return { generation, startGeneration, dismissGeneration };
}
