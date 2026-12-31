/**
 * Surfaces `vault:note-conflict` events (plus any conflicts recorded before
 * the frontend mounted) as persistent toasts: a note changed in Sourcework and
 * outside it at once, and both versions were kept.
 * Mount once in App.tsx.
 */

import { useContext, useEffect } from 'react';

import { QueryClientContext } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { queryClient as defaultQueryClient } from '@/lib/query/queryClient';

export function useVaultConflictListener(): void {
  const api = useApi();
  const queryClient = useContext(QueryClientContext) ?? defaultQueryClient;

  useEffect(() => {
    let cancelled = false;
    let cleanup: (() => void) | undefined;

    void import('./vaultConflictSubscription')
      .then(({ startVaultConflictSubscription }) => {
        if (cancelled) return;
        cleanup = startVaultConflictSubscription(api, queryClient);
      })
      .catch((err) => {
        console.error('[useVaultConflictListener] failed to load listener:', err);
      });

    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, [api, queryClient]);
}
