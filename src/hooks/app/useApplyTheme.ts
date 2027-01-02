/**
 * useApplyTheme Hook
 *
 * Applies theme from canonical backend settings (ui.theme) plus local
 * appearance preferences (color palette preset and translucent sidebar)
 * to `document.documentElement`.
 *
 * Usage:
 *   Call once at the app root (App.tsx) to apply theme globally.
 */

import { useEffect, useLayoutEffect, useSyncExternalStore } from 'react';

import { isTauri } from '@tauri-apps/api/core';

import { hasWindowMaterial } from '@/lib/dom/windowMaterial';
import { useSettingsQuery } from '@/shared/settings/useSettingsQuery';
import { useAppearanceStore } from '@/stores/appearanceStore';
import { logger } from '@/utils/diagnostics/logger';

type ResolvedTheme = 'light' | 'dark';
// Also read by public/theme-bootstrap.js before the application bundle loads.
const THEME_CACHE_KEY = 'lattice-theme';

function resolveSystemTheme(): ResolvedTheme {
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

function normalizeTheme(value: string | undefined): 'light' | 'dark' | 'system' {
  if (value === 'light' || value === 'dark' || value === 'system') return value;
  return 'system';
}

function cachedTheme() {
  try {
    return normalizeTheme(localStorage.getItem(THEME_CACHE_KEY) ?? undefined);
  } catch {
    return 'system';
  }
}

function subscribeSystemTheme(onChange: () => void): () => void {
  const media = window.matchMedia('(prefers-color-scheme: dark)');
  media.addEventListener('change', onChange);
  return () => media.removeEventListener('change', onChange);
}

export function useApplyTheme() {
  const { data } = useSettingsQuery();
  const theme = useEffectiveTheme();
  const preset = useAppearanceStore((state) => state.preset);
  const vibrancy = useAppearanceStore((state) => state.vibrancy);
  const highContrast = useAppearanceStore((state) => state.highContrast);
  const density = useAppearanceStore((state) => state.density);

  useLayoutEffect(() => {
    const root = document.documentElement;
    const isDark = theme === 'dark';
    const nextVibrancy = vibrancy ? 'on' : 'off';
    const nextContrast = highContrast ? 'high' : 'default';
    const visualChanged =
      root.getAttribute('data-theme') !== theme ||
      root.classList.contains('dark') !== isDark ||
      root.getAttribute('data-preset') !== preset ||
      root.getAttribute('data-contrast') !== nextContrast;
    if (visualChanged) {
      root.setAttribute('data-theme-switching', '');
    }
    root.setAttribute('data-theme', theme);
    root.setAttribute('data-preset', preset);
    root.setAttribute('data-vibrancy', nextVibrancy);
    root.setAttribute('data-contrast', nextContrast);
    root.setAttribute('data-density', density);
    root.toggleAttribute('data-window-material', hasWindowMaterial());
    root.classList.toggle('dark', isDark);
    root.style.colorScheme = theme;
    if (visualChanged) {
      // Flush style recalculation while transitions are suppressed so theme
      // colors snap synchronously without a mid-transition contrast inversion.
      void root.offsetHeight;
      root.removeAttribute('data-theme-switching');
    }
    // Only cache settings confirmed by the backend, never a pending selection
    // or the temporary fallback while settings are still loading.
    if (data) {
      try {
        localStorage.setItem(THEME_CACHE_KEY, normalizeTheme(data.ui.theme));
      } catch {
        // A storage failure must not prevent applying the saved preference.
      }
    }
  }, [data, theme, preset, vibrancy, highContrast, density]);

  // The title bar and native menus are drawn by the system, which has to be told.
  const chosenTheme = data ? normalizeTheme(data.ui.theme) : undefined;
  useEffect(() => {
    if (!chosenTheme || !isTauri()) return;
    import('@/shared/runtime/nativeWindow')
      .then(({ setCurrentWindowTheme }) => setCurrentWindowTheme(chosenTheme === 'system' ? null : chosenTheme))
      .catch((error: unknown) => logger.warn('Could not set the window theme', { error }));
  }, [chosenTheme]);

  // Native desktop polish: subtly quiet sidebar chrome when the window moves to the background.
  useEffect(() => {
    const root = document.documentElement;
    const syncFocus = () => {
      root.setAttribute('data-window-focused', document.hasFocus() ? 'true' : 'false');
    };
    const onFocus = () => root.setAttribute('data-window-focused', 'true');
    const onBlur = () => root.setAttribute('data-window-focused', 'false');
    syncFocus();
    window.addEventListener('focus', onFocus);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('blur', onBlur);
    };
  }, []);
}

/** Keep JS-rendered previews in sync with the same theme as the app shell. */
export function useEffectiveTheme(): ResolvedTheme {
  const { data } = useSettingsQuery();
  const theme = data ? normalizeTheme(data.ui.theme) : cachedTheme();
  const systemTheme = useSyncExternalStore<ResolvedTheme>(subscribeSystemTheme, resolveSystemTheme, () => 'light');
  return theme === 'system' ? systemTheme : theme;
}
