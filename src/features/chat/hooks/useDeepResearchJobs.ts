import { useEffect, useRef } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  conversationUiStore,
  isResumedTurn,
  resumedTurnId,
} from '@/features/chat/stores/conversationUiStore';
import { conversationKeys } from '@/shared/conversations/conversationKeys';
import { isJobFinished, listJobs, useJobStatus, type JobDto } from '@/shared/jobs/jobs';

/** The job kind of a deep research turn; its subject is the conversation. */
export const DEEP_RESEARCH_JOB = 'chat.deep_research';

/** The conversation whose thread a finished research job changed, unless this window asked for that turn and is waiting on it. */
export function researchToRefresh(job: JobDto, waitingOn: ReadonlyMap<string, string>): string | null {
  if (job.kind !== DEEP_RESEARCH_JOB || !isJobFinished(job) || !job.subjectId) return null;
  const turn = waitingOn.get(job.subjectId);
  return turn === undefined || isResumedTurn(turn) ? job.subjectId : null;
}

/** Shows `job`'s conversation as answering, so it can be stopped. */
function showResumed(job: JobDto): void {
  const { subjectId } = job;
  if (!subjectId) return;
  conversationUiStore.setState((state) =>
    state.inFlightGenerations.has(subjectId)
      ? state
      : { inFlightGenerations: new Map(state.inFlightGenerations).set(subjectId, resumedTurnId(job.id)) });
}

function hideResumed(job: JobDto): void {
  const { subjectId } = job;
  if (!subjectId) return;
  conversationUiStore.setState((state) => {
    if (state.inFlightGenerations.get(subjectId) !== resumedTurnId(job.id)) return state;
    const inFlightGenerations = new Map(state.inFlightGenerations);
    inFlightGenerations.delete(subjectId);
    return { inFlightGenerations };
  });
}

/**
 * A research turn resumed after a restart answers no request of this window.
 * Until it ends its conversation shows as answering, with a way to stop it;
 * then the conversation is read again so the answer, or the failed question,
 * shows. A turn this window asked for is left to the request waiting on it.
 */
export function useDeepResearchJobs(): void {
  const api = useApi();
  const client = useQueryClient();
  // A job can end while the list that still calls it running is on its way.
  const finished = useRef(new Set<string>());
  useJobStatus((job) => {
    if (job.kind !== DEEP_RESEARCH_JOB || !isJobFinished(job)) return;
    finished.current.add(job.id);
    const conversationId = researchToRefresh(job, conversationUiStore.getState().inFlightGenerations);
    hideResumed(job);
    if (!conversationId) return;
    void client.invalidateQueries({ queryKey: conversationKeys.messages(conversationId) });
    void client.invalidateQueries({ queryKey: conversationKeys.detail(conversationId) });
  });
  useEffect(() => {
    let mounted = true;
    listJobs([DEEP_RESEARCH_JOB], api)
      .then((jobs) => {
        if (!mounted) return;
        for (const job of jobs) {
          if (!isJobFinished(job) && !finished.current.has(job.id)) showResumed(job);
        }
      })
      .catch((error: unknown) => {
        console.error('[deep research] Could not read the turns still running:', error);
      });
    return () => { mounted = false; };
  }, [api]);
}
