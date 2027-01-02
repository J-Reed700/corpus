import { create } from 'zustand';

export type ThemePreset = 'copper' | 'obsidian' | 'nordic' | 'rosewood';
export type UiDensity = 'compact' | 'default' | 'comfortable';

export interface ThemePresetMeta {
  id: ThemePreset;
  label: string;
  description: string;
  swatchDark: { bg: string; rail: string; surface: string; accent: string };
  swatchLight: { bg: string; rail: string; surface: string; accent: string };
}

export interface UiDensityMeta {
  id: UiDensity;
  label: string;
  description: string;
}

export const UI_DENSITIES: readonly UiDensityMeta[] = [
  { id: 'compact', label: 'Compact', description: 'Tighter rhythm for dense lists and panes.' },
  { id: 'default', label: 'Default', description: 'Balanced desktop proportions.' },
  { id: 'comfortable', label: 'Comfortable', description: 'Generous breathing room for long sessions.' },
];

export const THEME_PRESETS: readonly ThemePresetMeta[] = [
  {
    id: 'copper',
    label: 'Copper',
    description: 'Warm stone with brushed copper accent.',
    swatchDark: { bg: '#171513', rail: '#100e0c', surface: '#1e1c19', accent: '#e7ad85' },
    swatchLight: { bg: '#f7f5f0', rail: '#efece6', surface: '#fdfcf9', accent: '#a64d33' },
  },
  {
    id: 'obsidian',
    label: 'Obsidian',
    description: 'Deep graphite with precision indigo accent.',
    swatchDark: { bg: '#111319', rail: '#0b0c10', surface: '#171a22', accent: '#949fff' },
    swatchLight: { bg: '#f8fafd', rail: '#ecf0f5', surface: '#fdfeff', accent: '#4f5fd1' },
  },
  {
    id: 'nordic',
    label: 'Nordic',
    description: 'Cool slate mist with glacier teal accent.',
    swatchDark: { bg: '#10161a', rail: '#090e12', surface: '#161e23', accent: '#68c3cc' },
    swatchLight: { bg: '#f4f9fc', rail: '#e7f0f5', surface: '#fcfefe', accent: '#007a85' },
  },
  {
    id: 'rosewood',
    label: 'Rosewood',
    description: 'Muted espresso with editorial rosewood accent.',
    swatchDark: { bg: '#1a1415', rail: '#120d0e', surface: '#221b1c', accent: '#e79ea6' },
    swatchLight: { bg: '#fbf6f6', rail: '#f2ecec', surface: '#fffcfc', accent: '#9f4654' },
  },
];

export const PRESET_STORAGE_KEY = 'lattice-preset';
export const VIBRANCY_STORAGE_KEY = 'lattice-vibrancy';
export const CONTRAST_STORAGE_KEY = 'lattice-high-contrast';
export const DENSITY_STORAGE_KEY = 'lattice-density';

export function normalizePreset(value: string | null | undefined): ThemePreset {
  if (value === 'copper' || value === 'obsidian' || value === 'nordic' || value === 'rosewood') {
    return value;
  }
  return 'copper';
}

export function normalizeDensity(value: string | null | undefined): UiDensity {
  if (value === 'compact' || value === 'default' || value === 'comfortable') {
    return value;
  }
  return 'default';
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

function readStoredHighContrast(): boolean {
  try {
    return localStorage.getItem(CONTRAST_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

function readStoredDensity(): UiDensity {
  try {
    return normalizeDensity(localStorage.getItem(DENSITY_STORAGE_KEY));
  } catch {
    return 'default';
  }
}

interface AppearanceState {
  preset: ThemePreset;
  vibrancy: boolean;
  highContrast: boolean;
  density: UiDensity;
  setPreset: (preset: ThemePreset) => void;
  setVibrancy: (enabled: boolean) => void;
  toggleVibrancy: () => void;
  setHighContrast: (enabled: boolean) => void;
  toggleHighContrast: () => void;
  setDensity: (density: UiDensity) => void;
  reset: () => void;
}

export const useAppearanceStore = create<AppearanceState>((set, get) => ({
  preset: readStoredPreset(),
  vibrancy: readStoredVibrancy(),
  highContrast: readStoredHighContrast(),
  density: readStoredDensity(),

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

  setHighContrast: (highContrast) => {
    try {
      localStorage.setItem(CONTRAST_STORAGE_KEY, highContrast ? '1' : '0');
    } catch {
      // Preference only.
    }
    set({ highContrast });
  },

  toggleHighContrast: () => {
    get().setHighContrast(!get().highContrast);
  },

  setDensity: (density) => {
    const normalized = normalizeDensity(density);
    try {
      localStorage.setItem(DENSITY_STORAGE_KEY, normalized);
    } catch {
      // Preference only.
    }
    set({ density: normalized });
  },

  reset: () => {
    try {
      localStorage.removeItem(PRESET_STORAGE_KEY);
      localStorage.removeItem(VIBRANCY_STORAGE_KEY);
      localStorage.removeItem(CONTRAST_STORAGE_KEY);
      localStorage.removeItem(DENSITY_STORAGE_KEY);
    } catch {
      // Preference only.
    }
    set({ preset: 'copper', vibrancy: true, highContrast: false, density: 'default' });
  },
}));
