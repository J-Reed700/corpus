import { useCallback, useMemo } from 'react';

import { type Mutation, type QueryClient, useMutationState, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  clearSettledMutations,
  createClientUiState,
  hasPendingMutation,
  KEPT_FOR_SESSION,
} from '@/features/learning/api/mutationCache';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import type * as Wire from '@/lib/bindings';
import { newId } from '@/lib/contracts/apiResult';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { listJobs, newerJob, onJobStatus, useJobStatus } from '@/shared/jobs/jobs';
import { unwrapApiResult } from '@/types/api/result';

import { programApi } from './programApi';
import { sessionApi } from '../../session/sessionApi';

export const PRACTICE_BUILD_JOB_KIND = 'learning.practice_build';

export interface CodingBuildChoice {
  lessonId?: string | null;
  form: Wire.Form;
  setting: Wire.Setting;
  language: string;
  difficulty: Wire.ProblemDifficulty;
  focus?: string | null;
  budgetSeconds?: number | null;
}

export type CodingBuildPhase =
  | { kind: 'building' }
  | { kind: 'built' }
  | { kind: 'starting' }
  | { kind: 'ready'; sessionId: string }
  | { kind: 'failed'; message: string; stage: 'build' | 'start' };

export interface CodingBuildHandle {
  programId: string;
  choice: CodingBuildChoice;
  operationId: string;
  startOperationId: string;
  jobId: string | null;
  step: number;
  phase: CodingBuildPhase;
  activityId: string | null;
}

export interface StartBuildVariables {
  choice: CodingBuildChoice;
  operationId: string;
  startOperationId: string;
  token: number;
}

export interface StartBuildResult {
  jobId: string;
  attachedJob?: Wire.JobDto;
}

export interface StartSessionVariables {
  startOperationId: string;
  activityId: string;
  choice: CodingBuildChoice;
  token: number;
}

export const codingBuildStartMutationKey = (programId: string) =>
  ['learning', 'coding-build', 'start', programId] as const;

export const codingBuildSessionMutationKey = (programId: string) =>
  ['learning', 'coding-build', 'session', programId] as const;

export function isCodingBuildSubject(subjectId: string | null | undefined, programId: string): boolean {
  return subjectId === `${programId}:coding` || subjectId === programId;
}

export function isCodingBuildActive(handle: CodingBuildHandle | undefined): boolean {
  return Boolean(handle && (handle.phase.kind === 'building' || handle.phase.kind === 'starting'));
}

export function sameCodingBuildChoice(a: CodingBuildChoice, b: CodingBuildChoice): boolean {
  return (
    (a.lessonId ?? null) === (b.lessonId ?? null) &&
    a.form === b.form &&
    a.setting === b.setting &&
    a.language === b.language &&
    a.difficulty === b.difficulty &&
    (a.focus ?? null) === (b.focus ?? null) &&
    (a.budgetSeconds ?? null) === (b.budgetSeconds ?? null)
  );
}

interface ProgramBuildCoordination {
  token: number;
  ignoredJobIds: Record<string, true>;
  inFlightStart: Promise<void> | null;
  pendingDiscardStarts: Promise<void>[];
}

const DEFAULT_COORD: ProgramBuildCoordination = {
  token: 0,
  ignoredJobIds: {},
  inFlightStart: null,
  pendingDiscardStarts: [],
};

const codingBuildCoord = createClientUiState<Record<string, ProgramBuildCoordination>>(() => ({}));
const EMPTY_JOB_EVENTS: Record<string, Wire.JobDto> = {};
const codingBuildJobEvents = createClientUiState<Record<string, Record<string, Wire.JobDto>>>(() => ({}));

function jobEventsOf(client: QueryClient, programId: string): Record<string, Wire.JobDto> {
  return codingBuildJobEvents.get(client)[programId] ?? EMPTY_JOB_EVENTS;
}

/** Keeps the newest status of a program's build job; an older one arriving late changes nothing. */
export function recordCodingBuildJob(client: QueryClient, programId: string, job: Wire.JobDto): void {
  codingBuildJobEvents.set(client, (all) => {
    const jobs = all[programId] ?? EMPTY_JOB_EVENTS;
    const known = jobs[job.id];
    if (known && newerJob(known, job) === known) return all;
    return { ...all, [programId]: { ...jobs, [job.id]: job } };
  });
}

/** Stops following the running build of each program. */
const buildWatches = new WeakMap<QueryClient, Map<string, () => void>>();

function stopWatchingBuild(client: QueryClient, programId: string): void {
  const watches = buildWatches.get(client);
  watches?.get(programId)?.();
  watches?.delete(programId);
}

function stopWatchingSettledBuild(client: QueryClient, programId: string): void {
  if (getCodingBuildHandle(client, programId)?.phase.kind !== 'building') {
    stopWatchingBuild(client, programId);
  }
}

/**
 * Follows a build until it finishes, whether or not a screen is showing it: a
 * status published while the learner is elsewhere is not published again.
 */
function watchBuild(client: QueryClient, programId: string): void {
  let watches = buildWatches.get(client);
  if (!watches) {
    watches = new Map();
    buildWatches.set(client, watches);
  }
  if (watches.has(programId)) return;
  watches.set(
    programId,
    onJobStatus((job) => {
      if (job.kind !== PRACTICE_BUILD_JOB_KIND || !isCodingBuildSubject(job.subjectId, programId)) return;
      recordCodingBuildJob(client, programId, job);
      stopWatchingSettledBuild(client, programId);
    }),
  );
}

function coordOf(client: QueryClient, programId: string): ProgramBuildCoordination {
  return codingBuildCoord.get(client)[programId] ?? DEFAULT_COORD;
}

function patchCoord(
  client: QueryClient,
  programId: string,
  updater: (current: ProgramBuildCoordination) => ProgramBuildCoordination,
): void {
  codingBuildCoord.set(client, (all) => ({
    ...all,
    [programId]: updater(all[programId] ?? DEFAULT_COORD),
  }));
}

/**
 * Waits for the starts abandoned so far. One abandoned later may be the very
 * start that is waiting here, so it is not waited for.
 */
async function awaitPendingDiscardStarts(client: QueryClient, programId: string): Promise<void> {
  await Promise.all(coordOf(client, programId).pendingDiscardStarts);
}

/** Stops an abandoned build on the backend; one that already finished is left alone. */
function cancelAbandonedBuild(jobId: string, api: ApiClient) {
  void programApi.cancelBuild(jobId, api).catch((error: unknown) => {
    console.warn('[useCodingBuild] Could not cancel the abandoned build:', getErrorMessage(error));
  });
}

function removeAllMutations(client: QueryClient, mutationKey: readonly unknown[]): void {
  const cache = client.getMutationCache();
  for (const mutation of cache.findAll({ mutationKey, exact: true })) {
    cache.remove(mutation);
  }
}

export function isIgnoredCodingBuildJob(
  client: QueryClient,
  programId: string,
  jobId: string,
): boolean {
  return Boolean(coordOf(client, programId).ignoredJobIds[jobId]);
}

export async function listActivePracticeBuildJob(
  programId: string,
  client?: QueryClient,
  api: ApiClient = VaultAPI,
): Promise<Wire.JobDto | null> {
  try {
    if (client) {
      await awaitPendingDiscardStarts(client, programId);
    }
    const jobs = await listJobs([PRACTICE_BUILD_JOB_KIND], api);
    if (!Array.isArray(jobs)) return null;
    const ignored = client ? coordOf(client, programId).ignoredJobIds : undefined;
    return (
      jobs.find(
        (job) =>
          isCodingBuildSubject(job.subjectId, programId) &&
          !ignored?.[job.id] &&
          (job.status === 'pending' || job.status === 'running'),
      ) ?? null
    );
  } catch {
    return null;
  }
}

function latestState<T extends { submittedAt: number }>(states: readonly T[]): T | undefined {
  return states.reduce<T | undefined>(
    (best, state) => (!best || state.submittedAt >= best.submittedAt ? state : best),
    undefined,
  );
}

function deriveCodingBuildHandle(
  programId: string,
  startStates: readonly Mutation['state'][],
  sessionStates: readonly Mutation['state'][],
  jobEvents: Record<string, Wire.JobDto>,
  activeToken: number,
  ignoredJobIds: Record<string, true> = {},
): CodingBuildHandle | undefined {
  const validStarts = startStates.filter((state) => {
    const vars = state.variables as StartBuildVariables | undefined;
    return vars?.token === activeToken;
  });
  const latestStart = latestState(validStarts);
  if (!latestStart || latestStart.status === 'idle') return undefined;

  const vars = latestStart.variables as StartBuildVariables;
  if (latestStart.status === 'pending') {
    const earlyJob = Object.values(jobEvents).find(
      (candidate) => isCodingBuildSubject(candidate.subjectId, programId) && !ignoredJobIds[candidate.id],
    );
    return {
      programId,
      choice: vars.choice,
      operationId: vars.operationId,
      startOperationId: vars.startOperationId,
      jobId: earlyJob?.id ?? null,
      step: earlyJob?.progressCurrent ?? 0,
      phase: { kind: 'building' },
      activityId: earlyJob?.status === 'completed' ? earlyJob.resultRef : null,
    };
  }
  if (latestStart.status === 'error') {
    return {
      programId,
      choice: vars.choice,
      operationId: vars.operationId,
      startOperationId: vars.startOperationId,
      jobId: null,
      step: 0,
      phase: { kind: 'failed', message: getErrorMessage(latestStart.error), stage: 'build' },
      activityId: null,
    };
  }

  const data = latestStart.data as StartBuildResult | undefined;
  const jobId = data?.jobId ?? null;
  const job = (jobId ? jobEvents[jobId] : undefined) ?? data?.attachedJob ?? null;

  let step = job?.progressCurrent ?? 0;
  let activityId: string | null = null;
  let buildPhase: CodingBuildPhase = { kind: 'building' };
  if (job) {
    if (job.status === 'completed') {
      if (job.resultRef) {
        activityId = job.resultRef;
        buildPhase = { kind: 'built' };
      } else {
        buildPhase = {
          kind: 'failed',
          message: job.error ?? 'The built problem could not be opened.',
          stage: 'build',
        };
      }
    } else if (job.status === 'failed' || job.status === 'cancelled' || job.status === 'interrupted') {
      buildPhase = {
        kind: 'failed',
        message: job.error ?? 'The problem could not be built.',
        stage: 'build',
      };
    }
  }

  const matchingSessions = sessionStates.filter((state) => {
    const sVars = state.variables as StartSessionVariables | undefined;
    return sVars?.startOperationId === vars.startOperationId && sVars.token === activeToken;
  });
  const latestSession = latestState(matchingSessions);
  let phase: CodingBuildPhase = buildPhase;
  if (latestSession) {
    if (latestSession.status === 'pending') {
      phase = { kind: 'starting' };
    } else if (latestSession.status === 'success') {
      const session = latestSession.data as Wire.PracticeSessionDto | undefined;
      if (session?.sessionId) {
        phase = { kind: 'ready', sessionId: session.sessionId };
        step = Math.max(step, 3);
      }
    } else if (latestSession.status === 'error') {
      phase = { kind: 'failed', message: getErrorMessage(latestSession.error), stage: 'start' };
    }
  }

  return {
    programId,
    choice: vars.choice,
    operationId: vars.operationId,
    startOperationId: vars.startOperationId,
    jobId,
    step,
    phase,
    activityId,
  };
}

/** Reads the current coding build handle synchronously from `QueryClient`. */
export function getCodingBuildHandle(
  client: QueryClient,
  programId: string,
): CodingBuildHandle | undefined {
  const startStates = client
    .getMutationCache()
    .findAll({ mutationKey: codingBuildStartMutationKey(programId), exact: true })
    .map((m) => m.state);
  const sessionStates = client
    .getMutationCache()
    .findAll({ mutationKey: codingBuildSessionMutationKey(programId), exact: true })
    .map((m) => m.state);
  const jobEvents = jobEventsOf(client, programId);
  const coord = coordOf(client, programId);
  return deriveCodingBuildHandle(programId, startStates, sessionStates, jobEvents, coord.token, coord.ignoredJobIds);
}

/** Attaches an already-running backend job to `QueryClient` without spawning a new build. */
export function attachCodingBuildJob(
  client: QueryClient,
  programId: string,
  job: Wire.JobDto,
  fallbackChoice: CodingBuildChoice,
): void {
  const existing = getCodingBuildHandle(client, programId);
  if (existing?.jobId === job.id) return;
  recordCodingBuildJob(client, programId, job);
  const token = coordOf(client, programId).token;
  const startKey = codingBuildStartMutationKey(programId);
  removeAllMutations(client, startKey);
  client.getMutationCache().build(
    client,
    { mutationKey: startKey, ...KEPT_FOR_SESSION },
    {
      context: undefined,
      data: { jobId: job.id, attachedJob: job } satisfies StartBuildResult,
      error: null,
      failureCount: 0,
      failureReason: null,
      isPaused: false,
      status: 'success',
      submittedAt: Date.now(),
      variables: {
        choice: existing?.choice ?? fallbackChoice,
        operationId: existing?.operationId ?? newId(),
        startOperationId: existing?.startOperationId ?? newId(),
        token,
      } satisfies StartBuildVariables,
    },
  );
  watchBuild(client, programId);
  stopWatchingSettledBuild(client, programId);
}

/** Clears the coding build handle for `programId` without cancelling any backend job. */
export function clearCodingBuildHandle(client: QueryClient, programId: string): void {
  patchCoord(client, programId, (cur) => ({ ...cur, token: cur.token + 1 }));
  removeAllMutations(client, codingBuildStartMutationKey(programId));
  removeAllMutations(client, codingBuildSessionMutationKey(programId));
  stopWatchingBuild(client, programId);
}

/** Discards the coding build for `programId`, cancelling any running/in-flight backend build. */
export function discardCodingBuild(
  client: QueryClient,
  programId: string,
  api: ApiClient = VaultAPI,
): void {
  const handle = getCodingBuildHandle(client, programId);
  const jobId = handle?.jobId ?? null;
  if (jobId && handle?.phase.kind === 'building') {
    cancelAbandonedBuild(jobId, api);
  }
  const activeStart = coordOf(client, programId).inFlightStart;
  patchCoord(client, programId, (cur) => {
    const nextIgnored = jobId ? { ...cur.ignoredJobIds, [jobId]: true as const } : cur.ignoredJobIds;
    const nextPending = activeStart
      ? [...cur.pendingDiscardStarts, activeStart]
      : cur.pendingDiscardStarts;
    return {
      ...cur,
      token: cur.token + 1,
      ignoredJobIds: nextIgnored,
      inFlightStart: null,
      pendingDiscardStarts: nextPending,
    };
  });
  if (activeStart) {
    void activeStart.finally(() => {
      patchCoord(client, programId, (cur) => ({
        ...cur,
        pendingDiscardStarts: cur.pendingDiscardStarts.filter((p) => p !== activeStart),
      }));
    });
  }
  removeAllMutations(client, codingBuildStartMutationKey(programId));
  removeAllMutations(client, codingBuildSessionMutationKey(programId));
  stopWatchingBuild(client, programId);
}

/** Ensures a coding build is started (or reattached) for `programId` in `QueryClient`. */
export async function ensureCodingBuild(
  client: QueryClient,
  programId: string,
  choice: CodingBuildChoice,
  options: { forceNew?: boolean; api?: ApiClient } = {},
): Promise<void> {
  const forceNew = options.forceNew ?? false;
  const api = options.api ?? VaultAPI;
  const existing = getCodingBuildHandle(client, programId);
  if (!forceNew && existing) {
    if (
      existing.phase.kind === 'building' ||
      existing.phase.kind === 'starting' ||
      existing.phase.kind === 'built' ||
      existing.phase.kind === 'failed' ||
      (existing.phase.kind === 'ready' && sameCodingBuildChoice(existing.choice, choice))
    ) {
      return;
    }
  }
  const startKey = codingBuildStartMutationKey(programId);
  if (!forceNew && hasPendingMutation(client, startKey)) return;

  let token = 0;
  patchCoord(client, programId, (cur) => {
    token = cur.token + 1;
    return { ...cur, token };
  });
  clearSettledMutations(client, startKey);
  clearSettledMutations(client, codingBuildSessionMutationKey(programId));
  // What earlier builds reported is not this one's progress.
  codingBuildJobEvents.set(client, (all) => ({ ...all, [programId]: EMPTY_JOB_EVENTS }));
  watchBuild(client, programId);

  const operationId = newId();
  const startOperationId = newId();
  const vars: StartBuildVariables = { choice, operationId, startOperationId, token };

  let resolveStartSettled!: () => void;
  const startSettled = new Promise<void>((resolve) => {
    resolveStartSettled = resolve;
  });
  patchCoord(client, programId, (cur) => ({ ...cur, inFlightStart: startSettled }));

  const built = client.getMutationCache().build<StartBuildResult, unknown, StartBuildVariables, unknown>(
    client,
    {
      mutationKey: startKey,
      ...KEPT_FOR_SESSION,
      retry: false,
      mutationFn: async () => {
        try {
          if (!forceNew) {
            const runningJob = await listActivePracticeBuildJob(programId, client, api);
            if (coordOf(client, programId).token !== token) {
              return { jobId: '' };
            }
            if (runningJob) {
              recordCodingBuildJob(client, programId, runningJob);
              return { jobId: runningJob.id, attachedJob: runningJob };
            }
          }
          const result = await programApi.startBuild(
            {
              operationId,
              programId,
              lessonId: choice.lessonId ?? null,
              form: choice.form,
              language: choice.language,
              difficulty: choice.difficulty,
              focus: choice.focus ?? null,
            },
            api,
          );
          if (coordOf(client, programId).token !== token) {
            cancelAbandonedBuild(result.jobId, api);
            patchCoord(client, programId, (cur) => ({
              ...cur,
              ignoredJobIds: { ...cur.ignoredJobIds, [result.jobId]: true },
            }));
          }
          return { jobId: result.jobId };
        } finally {
          patchCoord(client, programId, (cur) =>
            cur.inFlightStart === startSettled ? { ...cur, inFlightStart: null } : cur,
          );
          resolveStartSettled();
        }
      },
    },
  );

  try {
    await built.execute(vars);
  } catch {
    // Failure is preserved on the mutation in MutationCache when token is still current.
  } finally {
    if (coordOf(client, programId).token !== token) {
      client.getMutationCache().remove(built);
    } else {
      stopWatchingSettledBuild(client, programId);
    }
  }
}

/**
 * Observes and drives coding problem builds. The start and the session live in
 * TanStack Query's `MutationCache`, the job's progress in client-scoped state
 * that `watchBuild` keeps current while no screen is mounted.
 */
export function useCodingBuild(programId: string) {
  const api = useApi();
  const client = useQueryClient();
  const startKey = useMemo(() => codingBuildStartMutationKey(programId), [programId]);
  const sessionKey = useMemo(() => codingBuildSessionMutationKey(programId), [programId]);

  useJobStatus((job) => {
    if (job.kind !== PRACTICE_BUILD_JOB_KIND) return;
    if (!isCodingBuildSubject(job.subjectId, programId)) return;
    recordCodingBuildJob(client, programId, job);
  });

  const jobEvents = codingBuildJobEvents.useSelector(
    client,
    useCallback((all) => all[programId] ?? EMPTY_JOB_EVENTS, [programId]),
  );

  const coord = codingBuildCoord.useSelector(
    client,
    useCallback((all) => all[programId] ?? DEFAULT_COORD, [programId]),
  );

  const startStates = useMutationState({
    filters: { mutationKey: startKey, exact: true },
    select: (item) => item.state,
  });

  const sessionStates = useMutationState({
    filters: { mutationKey: sessionKey, exact: true },
    select: (item) => item.state,
  });

  const handle = useMemo(
    () => deriveCodingBuildHandle(programId, startStates, sessionStates, jobEvents, coord.token, coord.ignoredJobIds),
    [coord.ignoredJobIds, coord.token, jobEvents, programId, sessionStates, startStates],
  );

  const ensureBuild = useCallback(
    (choice: CodingBuildChoice, forceNew = false) =>
      ensureCodingBuild(client, programId, choice, { forceNew, api }),
    [api, client, programId],
  );

  const attachBackendJob = useCallback(
    (job: Wire.JobDto, fallbackChoice: CodingBuildChoice) =>
      attachCodingBuildJob(client, programId, job, fallbackChoice),
    [client, programId],
  );

  const startSessionForBuild = useCallback(async (): Promise<string | null> => {
    const current = getCodingBuildHandle(client, programId);
    if (!current?.activityId) return null;
    if (hasPendingMutation(client, sessionKey)) return null;
    const token = coordOf(client, programId).token;
    clearSettledMutations(client, sessionKey);

    const vars: StartSessionVariables = {
      startOperationId: current.startOperationId,
      activityId: current.activityId,
      choice: current.choice,
      token,
    };
    const built = client.getMutationCache().build<Wire.PracticeSessionDto, unknown, StartSessionVariables, unknown>(
      client,
      {
        mutationKey: sessionKey,
        ...KEPT_FOR_SESSION,
        retry: false,
        mutationFn: async (input) =>
          unwrapApiResult(
            await sessionApi.startSession(
              {
                operationId: input.startOperationId,
                programId,
                activityId: input.activityId,
                setting: input.choice.setting,
                budgetSeconds: input.choice.budgetSeconds ?? null,
              },
              api,
            ),
          ),
      },
    );
    try {
      const session = await built.execute(vars);
      if (coordOf(client, programId).token !== token) {
        client.getMutationCache().remove(built);
        return null;
      }
      return session.sessionId;
    } catch {
      if (coordOf(client, programId).token !== token) {
        client.getMutationCache().remove(built);
      }
      return null;
    }
  }, [api, client, programId, sessionKey]);

  const clearHandle = useCallback(() => clearCodingBuildHandle(client, programId), [client, programId]);

  const discardBuild = useCallback(
    () => discardCodingBuild(client, programId, api),
    [api, client, programId],
  );

  return {
    handle,
    ignoredJobIds: coord.ignoredJobIds,
    ensureBuild,
    attachBackendJob,
    startSessionForBuild,
    clearHandle,
    discardBuild,
  };
}
