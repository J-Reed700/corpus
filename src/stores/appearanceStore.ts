import { create } from 'zustand';

export type ThemePreset = 'copper' | 'obsidian' | 'nordic' | 'rosewood';

export interface ThemePresetMeta {
  id: ThemePreset;
  label: string;
  description: string;
  swatchDark: { bg: string; rail: string; surface: string; accent: string };
  swatchLight: { bg: string; rail: string; surface: string; accent: string };
}

/**
 * Preset swatches mirror the canonical OKLCH-calibrated HSL tokens in
 * `src/index.css` so theme preview cards never drift from the live stylesheet.
 */
export const THEME_PRESETS: readonly ThemePresetMeta[] = [
  {
    id: 'copper',
    label: 'Copper',
    description: 'Warm stone with brushed copper accent.',
    swatchDark: {
      bg: 'hsl(30 5% 10.5%)',
      rail: 'hsl(30 6% 7.5%)',
      surface: 'hsl(30 5% 13%)',
      accent: 'hsl(22 58% 72%)',
    },
    swatchLight: {
      bg: 'hsl(40 26% 96.5%)',
      rail: 'hsl(38 18% 92.5%)',
      surface: 'hsl(42 45% 98.6%)',
      accent: 'hsl(12 52% 40%)',
    },
  },
  {
    id: 'obsidian',
    label: 'Obsidian',
    description: 'Deep graphite with precision indigo accent.',
    swatchDark: {
      bg: 'hsl(234 13% 9.2%)',
      rail: 'hsl(234 14% 6.5%)',
      surface: 'hsl(234 12% 11.8%)',
      accent: 'hsl(242 84% 76%)',
    },
    swatchLight: {
      bg: 'hsl(230 22% 97.5%)',
      rail: 'hsl(230 18% 93.5%)',
      surface: 'hsl(230 25% 99.6%)',
      accent: 'hsl(243 62% 55%)',
    },
  },
  {
    id: 'nordic',
    label: 'Nordic',
    description: 'Cool slate mist with glacier teal accent.',
    swatchDark: {
      bg: 'hsl(206 16% 10%)',
      rail: 'hsl(206 18% 7.2%)',
      surface: 'hsl(206 15% 12.8%)',
      accent: 'hsl(186 50% 62%)',
    },
    swatchLight: {
      bg: 'hsl(204 26% 97.2%)',
      rail: 'hsl(204 20% 93%)',
      surface: 'hsl(204 35% 99.4%)',
      accent: 'hsl(189 64% 30.5%)',
    },
  },
  {
    id: 'rosewood',
    label: 'Rosewood',
    description: 'Muted espresso with editorial rosewood accent.',
    swatchDark: {
      bg: 'hsl(350 9% 10%)',
      rail: 'hsl(350 10% 7.2%)',
      surface: 'hsl(350 9% 12.8%)',
      accent: 'hsl(352 48% 74%)',
    },
    swatchLight: {
      bg: 'hsl(355 20% 97.2%)',
      rail: 'hsl(355 14% 93%)',
      surface: 'hsl(355 30% 99.4%)',
      accent: 'hsl(350 45% 42%)',
    },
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
