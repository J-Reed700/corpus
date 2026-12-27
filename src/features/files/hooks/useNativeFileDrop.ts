import { useEffect } from 'react';

import { listenCurrentWindowDragDrop } from '@/shared/runtime/nativeWindow';

export interface UseNativeFileDropOptions {
  onDraggingChange: (dragging: boolean) => void;
  onPathsDropped: (paths: string[]) => void;
}

/**
 * Listens for native OS drag-and-drop events on the current Tauri window,
 * keeping `@tauri-apps/api/window` out of view components.
 */
export function useNativeFileDrop({
  onDraggingChange,
  onPathsDropped,
}: UseNativeFileDropOptions): void {
  useEffect(() => {
    let mounted = true;
    let unlisten: (() => void) | null = null;

    Promise.resolve()
      .then(() =>
        listenCurrentWindowDragDrop((event) => {
          if (!mounted) return;

          if (event.payload.type === 'over') {
            onDraggingChange(true);
            return;
          }

          if (event.payload.type === 'drop') {
            onDraggingChange(false);
            if (event.payload.paths?.length) {
              onPathsDropped(event.payload.paths);
            }
            return;
          }

          if (event.payload.type === 'leave') {
            onDraggingChange(false);
          }
        }),
      )
      .then((unlistenFn) => {
        if (!mounted) {
          unlistenFn();
          return;
        }
        unlisten = unlistenFn;
      })
      .catch((error) => {
        console.error('[BatchFileImport] Failed to listen for file drops:', error);
      });

    return () => {
      mounted = false;
      unlisten?.();
    };
  }, [onDraggingChange, onPathsDropped]);
}
