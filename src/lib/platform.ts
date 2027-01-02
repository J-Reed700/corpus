/**
 * Which desktop system this is, for shortcuts and the words that name them.
 *
 * Read from `navigator.platform`, as CodeMirror and ProseMirror do, so the
 * app's own shortcuts and its editors always agree on what the command key is.
 * The user agent is only a fallback: a browser can claim another system there.
 */

export type DesktopPlatform = 'mac' | 'windows' | 'linux';

function normalizePlatformToken(raw: string | undefined | null): DesktopPlatform | null {
  if (!raw) return null;
  const value = raw.toLowerCase();
  if (value.includes('mac') || value.includes('darwin')) return 'mac';
  if (value.includes('win')) return 'windows';
  if (value.includes('linux') || value.includes('x11') || value.includes('cros')) return 'linux';
  return null;
}

/** The system this window runs on. */
export function getPlatform(): DesktopPlatform {
  if (typeof navigator === 'undefined') return 'windows';
  return normalizePlatformToken(navigator.platform)
    ?? normalizePlatformToken(navigator.userAgent)
    ?? 'linux';
}

/** Whether the current environment is macOS. */
export function isMacOS(): boolean {
  return getPlatform() === 'mac';
}

/** Platform modifier key glyph (`⌘` on macOS, `Ctrl` elsewhere). */
export function getModKeyLabel(): '⌘' | 'Ctrl' {
  return isMacOS() ? '⌘' : 'Ctrl';
}

/** Platform modifier key prefix for inline shortcut labels (`⌘` or `Ctrl+`). */
export function getModKeyPrefix(): '⌘' | 'Ctrl+' {
  return isMacOS() ? '⌘' : 'Ctrl+';
}

/** Platform shift key label (`⇧` on macOS, `Shift` elsewhere). */
export function getShiftKeyLabel(): '⇧' | 'Shift' {
  return isMacOS() ? '⇧' : 'Shift';
}
