import { useCallback, useEffect, useMemo, useRef } from 'react';

import { registerPendingSave } from '@/lib/lifecycle/pendingSaves';

const pendingFlushes = new Set<Promise<unknown>>();

/**
 * Registers an in-flight note flush so a newly mounted editor (for example
 * reopening `/journals` right after an unmount flush or Studio navigation)
 * awaits the settling write before fetching fresh data.
 */
export function trackNoteFlush<T>(promise: Promise<T>): Promise<T> {
  const settled = promise.then(
    () => undefined,
    () => undefined,
  );
  pendingFlushes.add(settled);
  void settled.finally(() => {
    pendingFlushes.delete(settled);
  });
  return promise;
}

/** Awaits every currently tracked note flush (never throws). */
export async function awaitPendingNoteFlushes(): Promise<void> {
  while (pendingFlushes.size > 0) {
    await Promise.all([...pendingFlushes]);
  }
}

export interface UseNoteAutosaveOptions {
  /** Pause after the last edit before saving automatically. */
  delayMs: number;
  /** Returns whether there is currently unsaved work eligible to persist. */
  hasUnsavedChanges: () => boolean;
  /**
   * Persists the latest unsaved snapshot(s). Returning `true` acknowledges
   * success; returning `false` signals failure/conflict and stops retries.
   */
  onSave: () => Promise<boolean>;
  /** Registers `flush` with global shutdown/navigation pending-save registry. */
  registerGlobalFlush?: boolean;
  /** Flushes on `visibilitychange` (`hidden`) and `beforeunload`. */
  flushOnHideAndUnload?: boolean;
  /** Flushes remaining dirty edits on unmount (tracked for remounts). */
  flushOnUnmount?: boolean;
  /** Tracks every save in `pendingFlushes` so remounting views wait for it. */
  trackCrossMount?: boolean;
}

export interface UseNoteAutosaveHandle {
  /** Resets the debounce timer to run one save `delayMs` from now. */
  schedule: () => void;
  /** Cancels any pending debounce timer without touching in-flight saves. */
  cancelTimer: () => void;
  /**
   * Cancels any pending debounce timer, waits out any in-flight save, and
   * persists until `hasUnsavedChanges()` is false or a save it asked for fails.
   * An earlier save's failure does not stop it from trying what is unsaved now.
   */
  flush: () => Promise<boolean>;
  /**
   * Awaits any in-flight save without starting a new one. It leaves the timer
   * alone: call `cancelTimer` first to stop a pending save (before a delete).
   */
  drain: () => Promise<void>;
}

/**
 * Shared debounced-autosave coordinator. Guarantees that:
 * 1. Explicit flushes (navigation, save-now, unload) cancel any pending timer
 *    before persisting so the timer cannot fire a duplicate write afterward.
 * 2. Saves never overlap: concurrent triggers coalesce onto the in-flight save
 *    and only issue a follow-up write if newer edits arrived while it ran.
 * 3. A debounce saves once, so typing on does not turn into back-to-back saves.
 */
export function useNoteAutosave({
  delayMs,
  hasUnsavedChanges,
  onSave,
  registerGlobalFlush = true,
  flushOnHideAndUnload = false,
  flushOnUnmount = false,
  trackCrossMount = true,
}: UseNoteAutosaveOptions): UseNoteAutosaveHandle {
  const callbacksRef = useRef({ hasUnsavedChanges, onSave, trackCrossMount });
  callbacksRef.current = { hasUnsavedChanges, onSave, trackCrossMount };

  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inFlightRef = useRef<Promise<boolean> | null>(null);
  // Moves on every cancel, so a timer that fired and is still waiting stands down.
  const timerEpochRef = useRef(0);

  const cancelTimer = useCallback(() => {
    timerEpochRef.current += 1;
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const runSavePass = useCallback((): Promise<boolean> => {
    if (inFlightRef.current !== null) {
      return inFlightRef.current;
    }
    const raw = (async (): Promise<boolean> => {
      try {
        return await callbacksRef.current.onSave();
      } catch {
        return false;
      }
    })();
    const tracked = callbacksRef.current.trackCrossMount ? trackNoteFlush(raw) : raw;
    // Assign synchronously before any await so same-tick drain()/flush() sees it.
    inFlightRef.current = tracked;
    void tracked.finally(() => {
      if (inFlightRef.current === tracked) {
        inFlightRef.current = null;
      }
    });
    return tracked;
  }, []);

  const flush = useCallback((): Promise<boolean> => {
    cancelTimer();
    if (inFlightRef.current === null && !callbacksRef.current.hasUnsavedChanges()) {
      return Promise.resolve(true);
    }
    const run = (async (): Promise<boolean> => {
      // The running save may hold older text. Whether or not it lands, what is
      // still unsaved afterwards gets an attempt of its own.
      if (inFlightRef.current !== null) await inFlightRef.current;
      while (callbacksRef.current.hasUnsavedChanges()) {
        cancelTimer();
        const ok = await runSavePass();
        if (!ok) return false;
      }
      cancelTimer();
      return true;
    })();
    return callbacksRef.current.trackCrossMount ? trackNoteFlush(run) : run;
  }, [cancelTimer, runSavePass]);

  const saveAfterPause = useCallback(async (): Promise<void> => {
    const epoch = timerEpochRef.current;
    if (inFlightRef.current !== null) await inFlightRef.current;
    // A newer edit, a flush or a cancel while waiting owns what is unsaved now.
    if (epoch !== timerEpochRef.current) return;
    if (callbacksRef.current.hasUnsavedChanges()) await runSavePass();
  }, [runSavePass]);

  const schedule = useCallback(() => {
    cancelTimer();
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      void saveAfterPause();
    }, delayMs);
  }, [cancelTimer, delayMs, saveAfterPause]);

  const drain = useCallback(async (): Promise<void> => {
    while (inFlightRef.current !== null) {
      await inFlightRef.current;
    }
  }, []);

  useEffect(() => {
    if (!registerGlobalFlush) return;
    return registerPendingSave(() => flush());
  }, [flush, registerGlobalFlush]);

  useEffect(() => {
    if (!flushOnHideAndUnload) return;
    const onVisibility = () => {
      if (document.visibilityState === 'hidden' && callbacksRef.current.hasUnsavedChanges()) {
        void flush();
      }
    };
    const onBeforeUnload = (event: BeforeUnloadEvent) => {
      if (!callbacksRef.current.hasUnsavedChanges()) return;
      event.preventDefault();
      event.returnValue = '';
      void flush();
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.removeEventListener('beforeunload', onBeforeUnload);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [flush, flushOnHideAndUnload]);

  useEffect(
    () => () => {
      cancelTimer();
      if (flushOnUnmount && callbacksRef.current.hasUnsavedChanges()) {
        void flush();
      }
    },
    [cancelTimer, flush, flushOnUnmount],
  );

  return useMemo(
    () => ({ schedule, cancelTimer, flush, drain }),
    [cancelTimer, drain, flush, schedule],
  );
}
