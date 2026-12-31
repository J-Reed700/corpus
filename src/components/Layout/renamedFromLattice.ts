/**
 * Whether to tell the reader that the app they knew as Lattice is this one.
 *
 * Someone who used Lattice has view settings saved from then; on a new install there are none at the first start. So
 * `recordFirstStart` has to run before anything else saves one, and writes down that a new install has nothing to hear.
 */
const KEY = 'sourcework.renameNotice.dismissed';

export function recordFirstStart(): void {
  try {
    if (localStorage.length === 0) localStorage.setItem(KEY, '1');
  } catch {
    // Without storage the notice does not show.
  }
}

export function shouldShowRenameNotice(): boolean {
  try {
    return localStorage.getItem(KEY) === null;
  } catch {
    return false;
  }
}

export function dismissRenameNotice(): void {
  try {
    localStorage.setItem(KEY, '1');
  } catch {
    // It shows again at the next start.
  }
}
