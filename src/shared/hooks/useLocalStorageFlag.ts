import { useCallback, useState } from 'react';

/** Read a `'1'`/`'0'` boolean flag from `localStorage`, returning `defaultValue` when absent or unreadable. */
export function readLocalStorageFlag(key: string, defaultValue = false): boolean {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return defaultValue;
    return raw === '1';
  } catch {
    return defaultValue;
  }
}

/** Persist a boolean flag as `'1'`/`'0'` in `localStorage`, ignoring storage quota/privacy failures. */
export function writeLocalStorageFlag(key: string, value: boolean): void {
  try {
    localStorage.setItem(key, value ? '1' : '0');
  } catch {
    // Storage may be unavailable in private windows or restricted test environments.
  }
}

/**
 * Boolean UI preference persisted in `localStorage` as `'1'`/`'0'`.
 *
 * Returns `[flag, setFlag]` where `setFlag` accepts a boolean or functional updater
 * and mirrors every update to `localStorage`.
 */
export function useLocalStorageFlag(
  key: string,
  defaultValue = false,
): readonly [boolean, (next: boolean | ((prev: boolean) => boolean)) => void] {
  const [value, setValueState] = useState<boolean>(() => readLocalStorageFlag(key, defaultValue));

  const setValue = useCallback(
    (next: boolean | ((prev: boolean) => boolean)) => {
      setValueState((prev) => {
        const resolved = typeof next === 'function' ? next(prev) : next;
        writeLocalStorageFlag(key, resolved);
        return resolved;
      });
    },
    [key],
  );

  return [value, setValue] as const;
}
