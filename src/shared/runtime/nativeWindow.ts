import { getCurrentWindow, type DragDropEvent } from '@tauri-apps/api/window';

import type { Event, UnlistenFn } from '@tauri-apps/api/event';

/** Closes the current native Tauri window. */
export function closeCurrentWindow(): Promise<void> {
  return getCurrentWindow().close();
}

/** Subscribes to native file drag-and-drop events on the current Tauri window. */
export function listenCurrentWindowDragDrop(
  handler: (event: Event<DragDropEvent>) => void,
): Promise<UnlistenFn> {
  return getCurrentWindow().onDragDropEvent(handler);
}
