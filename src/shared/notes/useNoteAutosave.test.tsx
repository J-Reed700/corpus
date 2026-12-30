import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { deferred } from '@/tests/helpers/deferred';

import { awaitPendingNoteFlushes, useNoteAutosave } from './useNoteAutosave';

describe('useNoteAutosave', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('cancels a pending debounce timer when flushed early so only one save fires', async () => {
    let dirty = true;
    const onSave = vi.fn(async () => {
      dirty = false;
      return true;
    });

    const { result } = renderHook(() =>
      useNoteAutosave({
        delayMs: 750,
        hasUnsavedChanges: () => dirty,
        onSave,
      }),
    );

    act(() => result.current.schedule());
    await act(async () => {
      expect(await result.current.flush()).toBe(true);
    });
    expect(onSave).toHaveBeenCalledTimes(1);

    await act(async () => {
      vi.advanceTimersByTime(2000);
    });
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it('coalesces an explicit flush with an in-flight debounced save without double-writing', async () => {
    let dirty = true;
    const pending = deferred<boolean>();
    const onSave = vi.fn(() => pending.promise);

    const { result } = renderHook(() =>
      useNoteAutosave({
        delayMs: 750,
        hasUnsavedChanges: () => dirty,
        onSave,
      }),
    );

    act(() => result.current.schedule());
    act(() => {
      vi.advanceTimersByTime(750);
    });
    expect(onSave).toHaveBeenCalledTimes(1);

    let flushPromise!: Promise<boolean>;
    act(() => {
      flushPromise = result.current.flush();
    });
    expect(onSave).toHaveBeenCalledTimes(1);

    await act(async () => {
      dirty = false;
      pending.resolve(true);
      expect(await flushPromise).toBe(true);
    });
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it('persists newer edits typed while an earlier save was in flight', async () => {
    let text = 'first';
    let saved = '';
    const firstSave = deferred<boolean>();
    const savedValues: string[] = [];
    const onSave = vi.fn(() => {
      const snapshot = text;
      savedValues.push(snapshot);
      if (savedValues.length === 1) {
        return firstSave.promise.then((ok) => {
          if (ok) saved = snapshot;
          return ok;
        });
      }
      saved = snapshot;
      return Promise.resolve(true);
    });

    const { result } = renderHook(() =>
      useNoteAutosave({
        delayMs: 450,
        hasUnsavedChanges: () => text !== saved,
        onSave,
      }),
    );

    let flushPromise!: Promise<boolean>;
    act(() => {
      result.current.schedule();
      flushPromise = result.current.flush();
    });
    expect(onSave).toHaveBeenCalledTimes(1);

    // User types while first save is in flight.
    act(() => {
      text = 'second';
      result.current.schedule();
    });

    await act(async () => {
      firstSave.resolve(true);
      expect(await flushPromise).toBe(true);
    });

    expect(savedValues).toEqual(['first', 'second']);
    expect(saved).toBe('second');

    // No stray debounce save fires afterward.
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(onSave).toHaveBeenCalledTimes(2);
  });

  /** An editor whose first save stays open until the test settles it. */
  function renderEditor({ laterSavesLand = true } = {}) {
    const editor = { text: 'first', saved: '' };
    const sent: string[] = [];
    const firstSave = deferred<boolean>();
    const onSave = vi.fn(() => {
      const snapshot = editor.text;
      sent.push(snapshot);
      const outcome = sent.length === 1 ? firstSave.promise : Promise.resolve(laterSavesLand);
      return outcome.then((ok) => {
        if (ok) editor.saved = snapshot;
        return ok;
      });
    });
    const { result } = renderHook(() =>
      useNoteAutosave({
        delayMs: 450,
        hasUnsavedChanges: () => editor.text !== editor.saved,
        onSave,
      }),
    );
    act(() => result.current.schedule());
    act(() => {
      vi.advanceTimersByTime(450);
    });
    return { editor, sent, firstSave, result };
  }

  it('waits for the next pause instead of saving back to back while typing goes on', async () => {
    const { editor, sent, firstSave, result } = renderEditor();

    act(() => {
      editor.text = 'second';
      result.current.schedule();
    });
    await act(async () => {
      firstSave.resolve(true);
      await vi.advanceTimersByTimeAsync(449);
    });
    expect(sent).toEqual(['first']);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(sent).toEqual(['first', 'second']);
  });

  it.each([true, false])(
    'saves text whose pause ended during a save once that save settles (landed: %s)',
    async (landed) => {
      const { editor, sent, firstSave, result } = renderEditor();

      await act(async () => {
        editor.text = 'second';
        result.current.schedule();
        await vi.advanceTimersByTimeAsync(450);
      });
      expect(sent).toEqual(['first']);

      await act(async () => {
        firstSave.resolve(landed);
        await vi.advanceTimersByTimeAsync(0);
      });
      expect(sent).toEqual(['first', 'second']);
    },
  );

  it.each([true, false])(
    'flushes the newest text once after the save in flight fails (newest lands: %s)',
    async (newestLands) => {
      const { editor, sent, firstSave, result } = renderEditor({ laterSavesLand: newestLands });

      let flushed!: Promise<boolean>;
      act(() => {
        editor.text = 'second';
        flushed = result.current.flush();
      });
      await act(async () => {
        firstSave.resolve(false);
        expect(await flushed).toBe(newestLands);
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(5000);
      });
      expect(sent).toEqual(['first', 'second']);
    },
  );

  it('tracks unmount flushes so a remounting consumer can await them before fetching', async () => {
    let dirty = true;
    const pending = deferred<boolean>();
    const onSave = vi.fn(() => pending.promise);

    const view = renderHook(() =>
      useNoteAutosave({
        delayMs: 450,
        hasUnsavedChanges: () => dirty,
        onSave,
        flushOnUnmount: true,
      }),
    );

    view.unmount();
    expect(onSave).toHaveBeenCalledTimes(1);

    let settled = false;
    const barrier = awaitPendingNoteFlushes().then(() => {
      settled = true;
    });
    await Promise.resolve();
    expect(settled).toBe(false);

    await act(async () => {
      dirty = false;
      pending.resolve(true);
      await barrier;
    });
    expect(settled).toBe(true);
  });

  it('keeps awaitPendingNoteFlushes blocked across chained saves without an early-exit gap', async () => {
    let text = 'first';
    let saved = '';
    const firstSave = deferred<boolean>();
    const secondSave = deferred<boolean>();
    const savedValues: string[] = [];
    const onSave = vi.fn(() => {
      const snapshot = text;
      savedValues.push(snapshot);
      const gate = savedValues.length === 1 ? firstSave : secondSave;
      return gate.promise.then((ok) => {
        if (ok) saved = snapshot;
        return ok;
      });
    });

    const view = renderHook(() =>
      useNoteAutosave({
        delayMs: 450,
        hasUnsavedChanges: () => text !== saved,
        onSave,
        flushOnUnmount: true,
        trackCrossMount: true,
      }),
    );

    act(() => {
      view.result.current.schedule();
      vi.advanceTimersByTime(450);
    });
    expect(onSave).toHaveBeenCalledTimes(1);

    // Edit again while Save 1 is in flight, then unmount to trigger a chained flush.
    text = 'second';
    view.unmount();

    let barrierSettled = false;
    const barrier = awaitPendingNoteFlushes().then(() => {
      barrierSettled = true;
    });

    // Finish Save 1 while Save 2 is still in flight; barrier must stay pending.
    await act(async () => {
      firstSave.resolve(true);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(onSave).toHaveBeenCalledTimes(2);
    expect(barrierSettled).toBe(false);

    // Barrier resolves only once chained Save 2 completes.
    await act(async () => {
      secondSave.resolve(true);
      await barrier;
    });
    expect(barrierSettled).toBe(true);
    expect(savedValues).toEqual(['first', 'second']);
  });
});
