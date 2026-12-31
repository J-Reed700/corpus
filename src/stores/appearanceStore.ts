import { create } from 'zustand';

export type ThemePreset = 'copper' | 'obsidian' | 'nordic' | 'rosewood';

export interface ThemePresetMeta {
  id: ThemePreset;
  label: string;
  description: string;
  swatchDark: { bg: string; rail: string; surface: string; accent: string };
  swatchLight: { bg: string; rail: string; surface: string; accent: string };
}

export const THEME_PRESETS: readonly ThemePresetMeta[] = [
  {
    id: 'copper',
    label: 'Copper',
    description: 'Warm stone with brushed copper accent.',
    swatchDark: { bg: '#1c1b19', rail: '#141312', surface: '#23211f', accent: '#e1ad8e' },
    swatchLight: { bg: '#f8f7f4', rail: '#efede8', surface: '#fdfcfa', accent: '#9b4631' },
  },
  {
    id: 'obsidian',
    label: 'Obsidian',
    description: 'Deep graphite with precision indigo accent.',
    swatchDark: { bg: '#121318', rail: '#0d0e12', surface: '#181a21', accent: '#8e8ef6' },
    swatchLight: { bg: '#f7f8fb', rail: '#edeef3', surface: '#ffffff', accent: '#4d47d6' },
  },
  {
    id: 'nordic',
    label: 'Nordic',
    description: 'Cool slate mist with glacier teal accent.',
    swatchDark: { bg: '#151a1e', rail: '#101417', surface: '#1c2328', accent: '#6ec4cc' },
    swatchLight: { bg: '#f5f8fa', rail: '#e9eff3', surface: '#fcfdfe', accent: '#1e7684' },
  },
  {
    id: 'rosewood',
    label: 'Rosewood',
    description: 'Muted espresso with editorial rosewood accent.',
    swatchDark: { bg: '#1a1617', rail: '#131011', surface: '#221d1f', accent: '#dfa0a6' },
    swatchLight: { bg: '#f9f6f6', rail: '#f0eaea', surface: '#fefcfc', accent: '#9a3b48' },
  },
];

export const PRESET_STORAGE_KEY = 'lattice-preset';
export const VIBRANCY_STORAGE_KEY = 'lattice-vibrancy';

export function normalizePreset(value: string | null | undefined): ThemePreset {
  if (value === 'copper' || value === 'obsidian' || value === 'nordic' || value === 'rosewood') {
    return value;
  }
  return 'copper';
}

function readStoredPreset(): ThemePreset {
  try {
    return normalizePreset(localStorage.getItem(PRESET_STORAGE_KEY));
  } catch {
    return 'copper';
  }
}

function readStoredVibrancy(): boolean {
  try {
    const raw = localStorage.getItem(VIBRANCY_STORAGE_KEY);
    return raw !== '0';
  } catch {
    return true;
  }
}

interface AppearanceState {
  preset: ThemePreset;
  vibrancy: boolean;
  setPreset: (preset: ThemePreset) => void;
  setVibrancy: (enabled: boolean) => void;
  toggleVibrancy: () => void;
  reset: () => void;
}

export const useAppearanceStore = create<AppearanceState>((set, get) => ({
  preset: readStoredPreset(),
  vibrancy: readStoredVibrancy(),

  setPreset: (preset) => {
    const normalized = normalizePreset(preset);
    try {
      localStorage.setItem(PRESET_STORAGE_KEY, normalized);
    } catch {
      // Storage may be unavailable; in-memory preference still applies.
    }
    set({ preset: normalized });
  },

  setVibrancy: (vibrancy) => {
    try {
      localStorage.setItem(VIBRANCY_STORAGE_KEY, vibrancy ? '1' : '0');
    } catch {
      // Preference only.
    }
    set({ vibrancy });
  },

  toggleVibrancy: () => {
    get().setVibrancy(!get().vibrancy);
  },

  reset: () => {
    try {
      localStorage.removeItem(PRESET_STORAGE_KEY);
      localStorage.removeItem(VIBRANCY_STORAGE_KEY);
    } catch {
      // Preference only.
    }
    set({ preset: 'copper', vibrancy: true });
  },
}));
