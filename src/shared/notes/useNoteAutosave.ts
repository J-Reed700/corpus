import { useCallback, useEffect, useMemo, useRef } from 'react';

import { registerPendingSave } from '@/lib/pendingSaves';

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
  /** Resets the debounce timer to fire `delayMs` from now. */
  schedule: () => void;
  /** Cancels any pending debounce timer without touching in-flight saves. */
  cancelTimer: () => void;
  /**
   * Cancels any pending debounce timer, coalesces with any in-flight save, and
   * persists until `hasUnsavedChanges()` is false or `onSave()` returns false.
   */
  flush: () => Promise<boolean>;
  /**
   * Cancels any pending debounce timer and awaits any in-flight save without
   * starting a new save (used before deleting a note).
   */
  drain: () => Promise<void>;
}

/**
 * Shared debounced-autosave coordinator. Guarantees that:
 * 1. Explicit flushes (navigation, save-now, unload) cancel any pending timer
 *    before persisting so the timer cannot fire a duplicate write afterward.
 * 2. Saves never overlap: concurrent triggers coalesce onto the in-flight save
 *    and only issue a follow-up write if newer edits arrived while it ran.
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

  const cancelTimer = useCallback(() => {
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

  const flush = useCallback(async (): Promise<boolean> => {
    cancelTimer();
    if (inFlightRef.current !== null) {
      const priorOk = await inFlightRef.current;
      if (!priorOk) return false;
    }
    while (callbacksRef.current.hasUnsavedChanges()) {
      cancelTimer();
      const ok = await runSavePass();
      if (!ok) return false;
    }
    cancelTimer();
    return true;
  }, [cancelTimer, runSavePass]);

  const schedule = useCallback(() => {
    cancelTimer();
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      void flush();
    }, delayMs);
  }, [cancelTimer, delayMs, flush]);

  const drain = useCallback(async (): Promise<void> => {
    cancelTimer();
    while (inFlightRef.current !== null) {
      const pending = inFlightRef.current;
      await pending;
    }
  }, [cancelTimer]);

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
