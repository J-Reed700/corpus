/**
 * Invalidates vault-backed queries on `vault:note-imported` events.
 * Mount once in App.tsx.
 */

import { useEffect } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { TauriEventNames, EventSchemas, listenValidated } from '@/types/runtime/events';

import { invalidateVaultQueries } from './vaultInvalidation';

import type { UnlistenFn } from '@tauri-apps/api/event';

export function useVaultImportListener(): void {
  const queryClient = useQueryClient();

  useEffect(() => {
    const isMounted = { current: true };
    let unlisten: UnlistenFn | undefined;

    void (async () => {
      try {
        const handle = await listenValidated(
          TauriEventNames.Vault.NoteImported,
          EventSchemas.Vault.NoteImported,
          () => {
            invalidateVaultQueries(queryClient);
          },
          (err) => {
            console.error(
              '[useVaultImportListener] payload validation failed:',
              err.format(),
            );
          },
        );

        if (!isMounted.current) {
          handle();
          return;
        }
        unlisten = handle;
      } catch (err) {
        console.error('[useVaultImportListener] failed to subscribe:', err);
      }
    })();

    return () => {
      isMounted.current = false;
      unlisten?.();
    };
  }, [queryClient]);
}
