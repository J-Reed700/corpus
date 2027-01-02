import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  getModKeyLabel,
  getModKeyPrefix,
  getPlatform,
  getShiftKeyLabel,
  isMacOS,
} from '@/lib/platform';

import {
  MOTION_DURATION_MS,
  MOTION_DURATION_S,
  MOTION_EASE,
  MOTION_EASE_TUPLE,
  MOTION_SPRING,
  TOOLTIP_DELAY_MS,
  TOOLTIP_SKIP_DELAY_MS,
  prefersReducedMotion,
  runViewTransition,
} from '../tokens';

describe('motion tokens', () => {
  it('keeps ms and second durations aligned with CSS design tokens', () => {
    expect(MOTION_DURATION_MS).toEqual({
      instant: 80,
      fast: 120,
      base: 180,
      slow: 280,
    });
    expect(MOTION_DURATION_S.base).toBeCloseTo(0.18);
    expect(MOTION_EASE.out).toBe('cubic-bezier(0.23, 1, 0.32, 1)');
    expect(MOTION_EASE_TUPLE.out).toEqual([0.23, 1, 0.32, 1]);
    expect(MOTION_SPRING.snappy.type).toBe('spring');
    expect(TOOLTIP_DELAY_MS).toBe(350);
    expect(TOOLTIP_SKIP_DELAY_MS).toBe(200);
  });
});

interface MutableViewTransitionDoc {
  startViewTransition?: (cb: () => void | Promise<void>) => { finished: Promise<void> };
}

describe('runViewTransition', () => {
  const originalMatchMedia = window.matchMedia;
  const mutableDoc = document as unknown as MutableViewTransitionDoc;
  const originalStartViewTransition = mutableDoc.startViewTransition;

  const mockReducedMotion = (reduced: boolean) => {
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: vi.fn().mockImplementation((query: string) => ({
        matches: reduced && query.includes('prefers-reduced-motion'),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    });
  };

  beforeEach(() => {
    mockReducedMotion(false);
    document.documentElement.removeAttribute('data-view-transition');
    delete mutableDoc.startViewTransition;
  });

  afterEach(() => {
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: originalMatchMedia,
    });
    if (originalStartViewTransition === undefined) {
      delete mutableDoc.startViewTransition;
    } else {
      mutableDoc.startViewTransition = originalStartViewTransition;
    }
    document.documentElement.removeAttribute('data-view-transition');
  });

  it('runs the update synchronously when startViewTransition is unavailable', async () => {
    let ran = false;
    const promise = runViewTransition(() => {
      ran = true;
    });
    expect(ran).toBe(true);
    await promise;
    expect(document.documentElement).not.toHaveAttribute('data-view-transition');
  });

  it('uses document.startViewTransition when supported and cleans up data-view-transition', async () => {
    let resolveFinished!: () => void;
    const finished = new Promise<void>((resolve) => {
      resolveFinished = resolve;
    });
    const startViewTransition = vi.fn((cb: () => void | Promise<void>) => {
      expect(document.documentElement).toHaveAttribute('data-view-transition', '');
      void cb();
      return { finished };
    });
    mutableDoc.startViewTransition = startViewTransition;

    const update = vi.fn();
    const done = runViewTransition(update);
    expect(startViewTransition).toHaveBeenCalledTimes(1);
    expect(update).toHaveBeenCalledTimes(1);

    resolveFinished();
    await done;
    expect(document.documentElement).not.toHaveAttribute('data-view-transition');
  });

  it('keeps data-view-transition active across overlapping transitions until the last one settles', async () => {
    const resolvers: Array<() => void> = [];
    const startViewTransition = vi.fn((cb: () => void | Promise<void>) => {
      void cb();
      const finished = new Promise<void>((resolve) => {
        resolvers.push(resolve);
      });
      return { finished };
    });
    mutableDoc.startViewTransition = startViewTransition;

    const first = runViewTransition(({ isViewTransition }) => {
      expect(isViewTransition).toBe(true);
    });
    const second = runViewTransition(({ isViewTransition }) => {
      expect(isViewTransition).toBe(true);
    });

    expect(document.documentElement).toHaveAttribute('data-view-transition', '');

    // First transition finishes/skips while second is still running.
    resolvers[0]?.();
    await first;
    expect(document.documentElement).toHaveAttribute('data-view-transition', '');

    // Second transition finishes — now attribute is cleared.
    resolvers[1]?.();
    await second;
    expect(document.documentElement).not.toHaveAttribute('data-view-transition');
  });

  it('bypasses startViewTransition when prefers-reduced-motion is enabled', async () => {
    mockReducedMotion(true);
    expect(prefersReducedMotion()).toBe(true);
    const startViewTransition = vi.fn();
    mutableDoc.startViewTransition = startViewTransition;

    const update = vi.fn();
    await runViewTransition(update);
    expect(startViewTransition).not.toHaveBeenCalled();
    expect(update).toHaveBeenCalledTimes(1);
  });

  it('falls back cleanly if startViewTransition throws', async () => {
    const startViewTransition = vi.fn(() => {
      throw new Error('transition unsupported');
    });
    mutableDoc.startViewTransition = startViewTransition;

    const update = vi.fn();
    await runViewTransition(update);
    expect(update).toHaveBeenCalledTimes(1);
    expect(document.documentElement).not.toHaveAttribute('data-view-transition');
  });
});

describe('platform detection', () => {
  const originalDatasetPlatform = document.documentElement.dataset.platform;

  afterEach(() => {
    if (originalDatasetPlatform === undefined) {
      delete document.documentElement.dataset.platform;
    } else {
      document.documentElement.dataset.platform = originalDatasetPlatform;
    }
  });

  it('reads canonical dataset.platform and derives modifier key labels', () => {
    document.documentElement.dataset.platform = 'macos';
    expect(getPlatform()).toBe('mac');
    expect(isMacOS()).toBe(true);
    expect(getModKeyLabel()).toBe('⌘');
    expect(getModKeyPrefix()).toBe('⌘');
    expect(getShiftKeyLabel()).toBe('⇧');

    document.documentElement.dataset.platform = 'windows';
    expect(getPlatform()).toBe('windows');
    expect(isMacOS()).toBe(false);
    expect(getModKeyLabel()).toBe('Ctrl');
    expect(getModKeyPrefix()).toBe('Ctrl+');
    expect(getShiftKeyLabel()).toBe('Shift');

    document.documentElement.dataset.platform = 'linux';
    expect(getPlatform()).toBe('linux');
    expect(isMacOS()).toBe(false);
  });
});
