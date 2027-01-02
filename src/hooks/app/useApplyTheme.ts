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
  const themePreference = data ? normalizeTheme(data.ui.theme) : cachedTheme();
  const theme = useEffectiveTheme();
  const preset = useAppearanceStore((state) => state.preset);
  const vibrancy = useAppearanceStore((state) => state.vibrancy);

  useLayoutEffect(() => {
    const root = document.documentElement;
    const isDark = theme === 'dark';
    const nextVibrancy = vibrancy ? 'on' : 'off';
    const visualChanged =
      root.getAttribute('data-theme') !== theme ||
      root.classList.contains('dark') !== isDark ||
      root.getAttribute('data-preset') !== preset;
    if (visualChanged) {
      root.setAttribute('data-theme-switching', '');
    }
    root.setAttribute('data-theme', theme);
    root.setAttribute('data-preset', preset);
    root.setAttribute('data-vibrancy', nextVibrancy);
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
  }, [data, theme, preset, vibrancy]);

  // Sync native OS window chrome (macOS vibrancy material & titlebar appearance)
  // with the active theme preference.
  useEffect(() => {
    if (!isTauri()) return;
    let cancelled = false;
    const nativeTheme = themePreference === 'system' ? null : themePreference;
    void import('@tauri-apps/api/window')
      .then(({ getCurrentWindow }) => {
        if (cancelled) return;
        return getCurrentWindow().setTheme(nativeTheme);
      })
      .catch(() => {
        // Unsupported platform or test runtime; DOM theme still applies.
      });
    return () => {
      cancelled = true;
    };
  }, [themePreference]);

  // Track macOS/desktop fullscreen state so `[data-platform="macos"][data-fullscreen="true"]`
  // collapses `--titlebar-inset` to 0px when traffic lights slide away.
  useEffect(() => {
    const root = document.documentElement;
    const setFullscreenAttr = (fullscreen: boolean) => {
      root.setAttribute('data-fullscreen', fullscreen ? 'true' : 'false');
    };

    const onDomFullscreenChange = () => {
      setFullscreenAttr(Boolean(document.fullscreenElement));
    };
    document.addEventListener('fullscreenchange', onDomFullscreenChange);

    if (!isTauri()) {
      onDomFullscreenChange();
      return () => {
        document.removeEventListener('fullscreenchange', onDomFullscreenChange);
      };
    }

    let disposed = false;
    let unlistenResize: (() => void) | undefined;

    void import('@tauri-apps/api/window')
      .then(async ({ getCurrentWindow }) => {
        if (disposed) return;
        const win = getCurrentWindow();
        const syncNativeFullscreen = async () => {
          try {
            const isFs = await win.isFullscreen();
            if (!disposed) setFullscreenAttr(isFs);
          } catch {
            // Ignore when window handle is unavailable.
          }
        };
        await syncNativeFullscreen();
        if (disposed) return;
        const unlisten = await win.onResized(() => {
          void syncNativeFullscreen();
        });
        if (disposed) {
          unlisten();
        } else {
          unlistenResize = unlisten;
        }
      })
      .catch(() => {
        // Ignore in non-Tauri environments.
      });

    return () => {
      disposed = true;
      unlistenResize?.();
      document.removeEventListener('fullscreenchange', onDomFullscreenChange);
    };
  }, []);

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
