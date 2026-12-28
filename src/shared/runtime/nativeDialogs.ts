import { open, type OpenDialogOptions } from '@tauri-apps/plugin-dialog';

/**
 * Shared wrapper around `@tauri-apps/plugin-dialog`'s file/directory picker so
 * view components never import Tauri native plugins directly.
 */
export function openNativeDialog<T extends OpenDialogOptions>(options?: T) {
  return open(options);
}
