import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { deferred } from '@/tests/deferred';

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
});
