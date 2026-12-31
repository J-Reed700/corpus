import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { invalidatePracticeSessions } from '@/features/learning/api/learningInvalidation';
import type * as Wire from '@/lib/bindings';
import { newId } from '@/lib/contracts/apiResult';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { unwrapApiResult } from '@/types/api/result';

import { sessionApi } from './sessionApi';
import { useObservation } from './useObservation';
import { useSessionClock } from './useSessionClock';

import type { Failure, KindDraft } from './kind';
import type { StatusState } from '../shared/StatusLine';

interface UseSessionArgs {
  programId: string;
  initial: Wire.PracticeSessionDto;
  draft: KindDraft;
}

/** The session's state and every call the screen makes on the engine. */
export function useSession({ programId, initial, draft }: UseSessionArgs) {
  const api = useApi();
  const client = useQueryClient();
  const sessionId = initial.sessionId;
  const [session, setSession] = useState(initial);
  const sessionRef = useRef(initial);
  const draftRef = useRef(draft);
  const movingRef = useRef(false);
  const checkingRef = useRef(false);
  const finishingRef = useRef(false);
  const errorNonceRef = useRef(0);
  const [activityAt, setActivityAt] = useState(0);
  const [checking, setChecking] = useState(false);
  const [asking, setAsking] = useState(false);
  const [finishing, setFinishing] = useState(false);
  const [moving, setMoving] = useState(false);
  const [replyBusy, setReplyBusy] = useState(false);
  const [replyError, setReplyError] = useState<{ message: string; nonce: number } | null>(null);
  const [sendError, setSendError] = useState<Failure | null>(null);
  const [actionError, setActionError] = useState<Failure | null>(null);

  const alive = useRef(true);
  const responding = useRef(false);
  const drainRef = useRef<() => Promise<void>>(async () => undefined);

  const apply = useCallback((next: Wire.PracticeSessionDto) => {
    sessionRef.current = next;
    setSession(next);
    if (next.cuePending) void drainRef.current();
  }, []);

  const drain = useCallback(async () => {
    if (responding.current) return;
    responding.current = true;
    setReplyBusy(true);
    setReplyError(null);
    try {
      while (alive.current && sessionRef.current.cuePending) {
        apply(unwrapApiResult(await sessionApi.respond({ programId, sessionId }, api)));
      }
    } catch (error) {
      if (alive.current) {
        setReplyError({ message: getErrorMessage(error), nonce: ++errorNonceRef.current });
      }
    } finally {
      responding.current = false;
      if (alive.current) setReplyBusy(false);
    }
  }, [api, apply, programId, sessionId]);

  useLayoutEffect(() => {
    draftRef.current = draft;
    drainRef.current = drain;
  }, [draft, drain]);

  useEffect(() => {
    alive.current = true;
    if (sessionRef.current.cuePending) void drainRef.current();
    return () => {
      alive.current = false;
    };
  }, []);

  const refresh = useCallback(async () => {
    try {
      const result = await sessionApi.getSession({ programId, sessionId }, api);
      if (result.ok) apply(result.data);
    } catch {
      /* the failure that led here is already shown */
    }
  }, [api, apply, programId, sessionId]);

  const touch = useCallback(() => setActivityAt((value) => value + 1), []);

  const isFinished = useCallback(() => sessionRef.current.finished, []);
  const { clock, elapsedMs } = useSessionClock(programId, initial, isFinished);
  useObservation({ programId, session, draft, activityAt, apply });

  const guarded = useCallback(
    async (work: () => Promise<Wire.PracticeSessionDto>, retry?: () => void) => {
      setActionError(null);
      try {
        apply(await work());
        return true;
      } catch (error) {
        setActionError({ message: getErrorMessage(error), retry });
        void refresh();
        return false;
      }
    },
    [apply, refresh],
  );

  const check = useCallback(
    async (
      scope: 'shown' | 'all',
      ids: { operationId: string; checkId: string } = { operationId: newId(), checkId: newId() },
    ) => {
      if (checkingRef.current) return;
      checkingRef.current = true;
      touch();
      setChecking(true);
      try {
        await guarded(
          async () => unwrapApiResult(await sessionApi.check({ ...ids, programId, sessionId, scope, piece: draftRef.current.piece() }, api)),
          () => void check(scope, ids),
        );
      } finally {
        checkingRef.current = false;
        setChecking(false);
      }
    },
    [api, guarded, programId, sessionId, touch],
  );

  const own = guarded;

  const ask = async (operationId = newId()) => {
    setAsking(true);
    await guarded(
      async () =>
        unwrapApiResult(
          await sessionApi.askHint(
            {
              operationId,
              programId,
              sessionId,
              piece: draftRef.current.piece(),
              expectedRevision: sessionRef.current.revision,
            },
            api,
          ),
        ),
      () => void ask(operationId),
    );
    setAsking(false);
  };

  const move = async (stage: Wire.Stage) => {
    if (movingRef.current) return;
    movingRef.current = true;
    setMoving(true);
    try {
      await guarded(async () =>
        unwrapApiResult(
          await sessionApi.moveStage(
            {
              operationId: newId(),
              programId,
              sessionId,
              stage,
              expectedRevision: sessionRef.current.revision,
            },
            api,
          ),
        ),
      );
    } finally {
      movingRef.current = false;
      setMoving(false);
    }
  };

  const changeSetting = (setting: Wire.Setting) =>
    guarded(async () =>
      unwrapApiResult(
        await sessionApi.setSetting(
          {
            operationId: newId(),
            programId,
            sessionId,
            setting,
            expectedRevision: sessionRef.current.revision,
          },
          api,
        ),
      ),
    );

  const reveal = () =>
    guarded(async () =>
      unwrapApiResult(await sessionApi.revealSolution({ operationId: newId(), programId, sessionId }, api)),
    );

  const send = async (content: string, spoken: boolean, operationId = newId()): Promise<'waiting' | 'no-reply' | 'failed'> => {
    touch();
    setSendError(null);
    setReplyError(null);
    try {
      const prevLastId = sessionRef.current.turns[sessionRef.current.turns.length - 1]?.id ?? null;
      const next = unwrapApiResult(
        await sessionApi.sendTurn(
          {
            operationId,
            programId,
            sessionId,
            content,
            spoken,
            piece: draftRef.current.piece(),
            expectedRevision: sessionRef.current.revision,
          },
          api,
        ),
      );
      apply(next);
      const latestTurn = next.turns[next.turns.length - 1];
      const hasImmediateReply = latestTurn
        ? latestTurn.id !== prevLastId && latestTurn.speaker !== 'learner'
        : false;
      return next.cuePending || hasImmediateReply ? 'waiting' : 'no-reply';
    } catch (error) {
      setSendError({
        message: getErrorMessage(error),
        nonce: ++errorNonceRef.current,
        retry: () => void send(content, spoken, operationId),
      });
      void refresh();
      return 'failed';
    }
  };

  const finish = async (operationId = newId()) => {
    if (finishingRef.current) return;
    finishingRef.current = true;
    setFinishing(true);
    try {
      const flushed = await draftRef.current.flush();
      if (!flushed) return;
      const finished = await guarded(
        async () => unwrapApiResult(await sessionApi.finish({ operationId, programId, sessionId, piece: draftRef.current.piece() }, api)),
        () => void finish(operationId),
      );
      if (finished) await invalidatePracticeSessions(client, programId);
    } finally {
      finishingRef.current = false;
      setFinishing(false);
    }
  };

  const shown = actionError ?? draft.failure;
  const status: StatusState | null = finishing
    ? { kind: 'busy', label: 'Writing your debrief…' }
    : shown
      ? { kind: 'error', message: shown.message, retry: shown.retry }
      : null;

  return {
    session,
    clock,
    elapsedMs,
    status,
    checking,
    asking,
    finishing,
    moving,
    replyBusy,
    threadError: replyError
      ? { message: replyError.message, nonce: replyError.nonce, retry: () => void drain() }
      : sendError,
    touch,
    check,
    own,
    ask,
    move,
    changeSetting,
    reveal,
    send,
    finish,
  };
}
