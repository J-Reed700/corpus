import { useCallback, useSyncExternalStore } from 'react';

import type { MutationKey, QueryClient } from '@tanstack/react-query';

/**
 * Spread into the options of every mutation whose outcome a screen reads back
 * with `useMutationState`. `useMutationState` does not observe a mutation, so
 * by default one that settled while its screen was closed is collected after
 * five minutes, taking its error, retry and result with it. These stay until
 * the next run of the same action clears them (`clearSettledMutations`), so at
 * most a handful are kept per key.
 */
export const KEPT_FOR_SESSION = { gcTime: Infinity } as const;

/**
 * Removes settled (non-pending) mutations matching `mutationKey` from TanStack
 * Query's `MutationCache` so observers using `useMutationState` clear dismissed
 * errors or completed results.
 */
export function clearSettledMutations(
  client: QueryClient,
  mutationKey: MutationKey,
  options?: { exact?: boolean },
): void {
  const cache = client.getMutationCache();
  for (const mutation of cache.findAll({ mutationKey, exact: options?.exact ?? true })) {
    if (mutation.state.status !== 'pending') {
      cache.remove(mutation);
    }
  }
}

/** Whether any mutation matching `mutationKey` is currently pending in `MutationCache`. */
export function hasPendingMutation(
  client: QueryClient,
  mutationKey: MutationKey,
  options?: { exact?: boolean },
): boolean {
  return client
    .getMutationCache()
    .findAll({ mutationKey, exact: options?.exact ?? true, status: 'pending' })
    .length > 0;
}

interface ClientCell<T> {
  value: T;
  listeners: Set<() => void>;
}

export interface ClientUiState<T> {
  get: (client: QueryClient) => T;
  set: (client: QueryClient, updater: (current: T) => T) => void;
  useSelector: <S>(client: QueryClient, selector: (state: T) => S) => S;
}

/**
 * State of a flow in progress, scoped to a `QueryClient` instance: what the
 * learner has open, not a second copy of what a query already caches.
 * Automatically garbage-collected per `QueryClient`, so
 * tab switches within one app session keep UI flags while tests stay isolated.
 */
export function createClientUiState<T>(initial: () => T): ClientUiState<T> {
  const cells = new WeakMap<QueryClient, ClientCell<T>>();

  const cellOf = (client: QueryClient): ClientCell<T> => {
    let cell = cells.get(client);
    if (!cell) {
      cell = { value: initial(), listeners: new Set() };
      cells.set(client, cell);
    }
    return cell;
  };

  const get = (client: QueryClient): T => cellOf(client).value;

  const set = (client: QueryClient, updater: (current: T) => T): void => {
    const cell = cellOf(client);
    const next = updater(cell.value);
    if (Object.is(next, cell.value)) return;
    cell.value = next;
    for (const listener of [...cell.listeners]) {
      listener();
    }
  };

  const useSelector = <S,>(client: QueryClient, selector: (state: T) => S): S => {
    const subscribe = useCallback(
      (listener: () => void) => {
        const cell = cellOf(client);
        cell.listeners.add(listener);
        return () => {
          cell.listeners.delete(listener);
        };
      },
      [client],
    );
    return useSyncExternalStore(
      subscribe,
      () => selector(cellOf(client).value),
      () => selector(cellOf(client).value),
    );
  };

  return { get, set, useSelector };
}
