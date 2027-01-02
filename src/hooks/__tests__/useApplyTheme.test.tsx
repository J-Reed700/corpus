import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { useAppearanceStore } from '@/stores/appearanceStore';

import { useApplyTheme, useEffectiveTheme } from '../app/useApplyTheme';

const nativeWindow = vi.hoisted(() => ({ isTauri: false, setCurrentWindowTheme: vi.fn() }));
vi.mock('@tauri-apps/api/core', async (original) => ({
  ...(await original<typeof import('@tauri-apps/api/core')>()),
  isTauri: () => nativeWindow.isTauri,
}));
vi.mock('@/shared/runtime/nativeWindow', () => ({ setCurrentWindowTheme: nativeWindow.setCurrentWindowTheme }));

const settings = vi.hoisted(() => ({ theme: 'system', loaded: true }));
vi.mock('@/shared/settings/useSettingsQuery', () => ({
  useSettingsQuery: () => ({ data: settings.loaded ? { ui: settings } : undefined }),
}));

beforeEach(() => {
  settings.theme = 'system';
  settings.loaded = true;
  nativeWindow.isTauri = false;
  nativeWindow.setCurrentWindowTheme.mockReset().mockResolvedValue(undefined);
  localStorage.clear();
  useAppearanceStore.setState({ preset: 'copper', vibrancy: true });
});
afterEach(() => {
  window.__SOURCEWORK_WINDOW_MATERIAL__ = undefined;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  localStorage.clear();
});

it('keeps the cached preference during loading or failure, then trusts the backend', () => {
  localStorage.setItem('lattice-theme', 'dark');
  settings.loaded = false;
  const { result, rerender } = renderHook(() => {
    useApplyTheme();
    return useEffectiveTheme();
  });
  expect(result.current).toBe('dark');
  expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
  expect(localStorage.getItem('lattice-theme')).toBe('dark');

  settings.loaded = true;
  settings.theme = 'light';
  rerender();
  expect(result.current).toBe('light');
  expect(localStorage.getItem('lattice-theme')).toBe('light');

  settings.theme = 'system';
  rerender();
  expect(localStorage.getItem('lattice-theme')).toBe('system');
});

it('still applies settings when storage is unavailable', () => {
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('Unavailable'); });
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('Unavailable'); });
  settings.loaded = false;
  const { rerender } = renderHook(useApplyTheme);
  expect(document.documentElement).toHaveAttribute('data-theme', 'light');
  settings.loaded = true;
  settings.theme = 'dark';
  rerender();
  expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
});

it('updates both document chrome and JS consumers when the OS theme changes', () => {
  let dark = false;
  const listeners = new Set<() => void>();
  vi.stubGlobal('matchMedia', () => ({
    get matches() { return dark; },
    addEventListener: (_: string, callback: () => void) => listeners.add(callback),
    removeEventListener: (_: string, callback: () => void) => listeners.delete(callback),
  }));
  const { result, rerender, unmount } = renderHook(() => {
    useApplyTheme();
    return useEffectiveTheme();
  });
  expect(result.current).toBe('light');
  act(() => { dark = true; listeners.forEach((callback) => callback()); });
  expect(result.current).toBe('dark');
  expect(document.documentElement).toHaveClass('dark');
  expect(document.documentElement.style.colorScheme).toBe('dark');
  settings.theme = 'light';
  rerender();
  expect(result.current).toBe('light');
  expect(document.documentElement).not.toHaveClass('dark');
  act(() => { dark = false; listeners.forEach((callback) => callback()); });
  act(() => { dark = true; listeners.forEach((callback) => callback()); });
  expect(result.current).toBe('light');
  unmount();
  expect(listeners.size).toBe(0);
});

it('suppresses CSS transitions synchronously during a theme switch and cleans up immediately', () => {
  settings.theme = 'dark';
  const { rerender } = renderHook(useApplyTheme);
  expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
  expect(document.documentElement).not.toHaveAttribute('data-theme-switching');

  const setAttributeSpy = vi.spyOn(document.documentElement, 'setAttribute');
  const removeAttributeSpy = vi.spyOn(document.documentElement, 'removeAttribute');

  settings.theme = 'light';
  rerender();

  expect(setAttributeSpy).toHaveBeenCalledWith('data-theme-switching', '');
  expect(removeAttributeSpy).toHaveBeenCalledWith('data-theme-switching');
  expect(document.documentElement).toHaveAttribute('data-theme', 'light');
  expect(document.documentElement).not.toHaveAttribute('data-theme-switching');
});

it('applies color palette preset and vibrancy attributes to the document root', () => {
  settings.theme = 'dark';
  renderHook(useApplyTheme);
  expect(document.documentElement).toHaveAttribute('data-preset', 'copper');
  expect(document.documentElement).toHaveAttribute('data-vibrancy', 'on');

  act(() => {
    useAppearanceStore.getState().setPreset('obsidian');
    useAppearanceStore.getState().setVibrancy(false);
  });
  expect(document.documentElement).toHaveAttribute('data-preset', 'obsidian');
  expect(document.documentElement).toHaveAttribute('data-vibrancy', 'off');
});

it('leaves the window see-through only where the system draws a material behind it', () => {
  renderHook(useApplyTheme).unmount();
  expect(document.documentElement).not.toHaveAttribute('data-window-material');
  window.__SOURCEWORK_WINDOW_MATERIAL__ = true;
  renderHook(useApplyTheme);
  expect(document.documentElement).toHaveAttribute('data-window-material');
});

it('gives the window frame the chosen theme, and leaves it to the system otherwise', async () => {
  nativeWindow.isTauri = true;
  settings.theme = 'dark';
  const { rerender } = renderHook(useApplyTheme);
  await waitFor(() => expect(nativeWindow.setCurrentWindowTheme).toHaveBeenLastCalledWith('dark'));
  settings.theme = 'system';
  rerender();
  await waitFor(() => expect(nativeWindow.setCurrentWindowTheme).toHaveBeenLastCalledWith(null));
});
