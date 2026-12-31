import { beforeEach, describe, expect, it } from 'vitest';

import {
  PRESET_STORAGE_KEY,
  THEME_PRESETS,
  VIBRANCY_STORAGE_KEY,
  normalizePreset,
  useAppearanceStore,
} from '../appearanceStore';

describe('appearanceStore', () => {
  beforeEach(() => {
    localStorage.clear();
    useAppearanceStore.setState({ preset: 'copper', vibrancy: true });
  });

  it('normalizes unknown presets back to copper', () => {
    expect(normalizePreset('obsidian')).toBe('obsidian');
    expect(normalizePreset('nordic')).toBe('nordic');
    expect(normalizePreset('rosewood')).toBe('rosewood');
    expect(normalizePreset('unknown')).toBe('copper');
    expect(normalizePreset(null)).toBe('copper');
  });

  it('persists preset and vibrancy choices', () => {
    expect(THEME_PRESETS.map((p) => p.id)).toEqual(['copper', 'obsidian', 'nordic', 'rosewood']);

    useAppearanceStore.getState().setPreset('nordic');
    expect(useAppearanceStore.getState().preset).toBe('nordic');
    expect(localStorage.getItem(PRESET_STORAGE_KEY)).toBe('nordic');

    useAppearanceStore.getState().setVibrancy(false);
    expect(useAppearanceStore.getState().vibrancy).toBe(false);
    expect(localStorage.getItem(VIBRANCY_STORAGE_KEY)).toBe('0');

    useAppearanceStore.getState().toggleVibrancy();
    expect(useAppearanceStore.getState().vibrancy).toBe(true);
    expect(localStorage.getItem(VIBRANCY_STORAGE_KEY)).toBe('1');
  });

  it('resets preset and vibrancy back to defaults and clears localStorage', () => {
    useAppearanceStore.getState().setPreset('rosewood');
    useAppearanceStore.getState().setVibrancy(false);
    useAppearanceStore.getState().reset();
    expect(useAppearanceStore.getState().preset).toBe('copper');
    expect(useAppearanceStore.getState().vibrancy).toBe(true);
    expect(localStorage.getItem(PRESET_STORAGE_KEY)).toBeNull();
    expect(localStorage.getItem(VIBRANCY_STORAGE_KEY)).toBeNull();
  });
});
