import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { usePrefersReducedMotion } from '../usePrefersReducedMotion';

describe('usePrefersReducedMotion', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('defaults to false when matchMedia is unavailable', () => {
    const original = window.matchMedia;
    Object.defineProperty(window, 'matchMedia', { configurable: true, value: undefined });
    try {
      const { result } = renderHook(() => usePrefersReducedMotion());
      expect(result.current).toBe(false);
    } finally {
      Object.defineProperty(window, 'matchMedia', { configurable: true, value: original });
    }
  });

  it('reads initial media query preference and tracks changes', () => {
    let listener: ((event: MediaQueryListEvent) => void) | null = null;
    const removeEventListener = vi.fn();
    const matchMedia = vi.fn(() => ({
      matches: true,
      addEventListener: (_type: string, cb: (event: MediaQueryListEvent) => void) => {
        listener = cb;
      },
      removeEventListener,
    }));
    const original = window.matchMedia;
    Object.defineProperty(window, 'matchMedia', { configurable: true, value: matchMedia });
    try {
      const { result, unmount } = renderHook(() => usePrefersReducedMotion());
      expect(result.current).toBe(true);

      act(() => {
        listener?.({ matches: false } as MediaQueryListEvent);
      });
      expect(result.current).toBe(false);

      unmount();
      expect(removeEventListener).toHaveBeenCalledTimes(1);
    } finally {
      Object.defineProperty(window, 'matchMedia', { configurable: true, value: original });
    }
  });
});
