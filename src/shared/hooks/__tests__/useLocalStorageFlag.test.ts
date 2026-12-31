import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import {
  readLocalStorageFlag,
  useLocalStorageFlag,
  writeLocalStorageFlag,
} from '../useLocalStorageFlag';

const TEST_KEY = 'test.flag.v1';

describe('useLocalStorageFlag', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults to false when unset and persists updates as 1/0', () => {
    const { result } = renderHook(() => useLocalStorageFlag(TEST_KEY));
    expect(result.current[0]).toBe(false);

    act(() => {
      result.current[1](true);
    });
    expect(result.current[0]).toBe(true);
    expect(localStorage.getItem(TEST_KEY)).toBe('1');

    act(() => {
      result.current[1]((prev) => !prev);
    });
    expect(result.current[0]).toBe(false);
    expect(localStorage.getItem(TEST_KEY)).toBe('0');
  });

  it('honors a true default when unset and reads explicit 0 as false', () => {
    expect(readLocalStorageFlag(TEST_KEY, true)).toBe(true);
    writeLocalStorageFlag(TEST_KEY, false);
    expect(readLocalStorageFlag(TEST_KEY, true)).toBe(false);
    writeLocalStorageFlag(TEST_KEY, true);
    expect(readLocalStorageFlag(TEST_KEY, false)).toBe(true);
  });
});
