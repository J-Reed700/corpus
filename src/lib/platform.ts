/**
 * Centralized desktop/browser platform detection.
 *
 * Reads the canonical `document.documentElement.dataset.platform` stamped at
 * boot (`src/main.tsx`), falling back to `navigator.userAgentData?.platform`
 * and `navigator.userAgent` rather than the deprecated `navigator.platform`.
 */

export type DesktopPlatform = 'mac' | 'windows' | 'linux';

interface NavigatorWithUAData extends Navigator {
  userAgentData?: {
    platform?: string;
  };
}

function normalizePlatformToken(raw: string | undefined | null): DesktopPlatform | null {
  if (!raw) return null;
  const value = raw.toLowerCase();
  if (value.includes('mac') || value.includes('darwin')) return 'mac';
  if (value.includes('win')) return 'windows';
  if (value.includes('linux') || value.includes('x11') || value.includes('cros')) return 'linux';
  return null;
}

/** Resolve the current operating system without touching deprecated `navigator.platform`. */
export function getPlatform(): DesktopPlatform {
  if (typeof document !== 'undefined') {
    const fromDataset = normalizePlatformToken(document.documentElement?.dataset?.platform);
    if (fromDataset) return fromDataset;
  }

  if (typeof navigator === 'undefined') {
    return 'windows';
  }

  const nav = navigator as NavigatorWithUAData;
  const fromUAData = normalizePlatformToken(nav.userAgentData?.platform);
  if (fromUAData) return fromUAData;

  const fromUserAgent = normalizePlatformToken(nav.userAgent);
  if (fromUserAgent) return fromUserAgent;

  return 'linux';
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
