import { create } from 'zustand';
import { persist } from 'zustand/middleware';

import { type ScopeValue, TARGET_KINDS, type TargetKind } from '@/features/memory/shared/memoryTargets';

export const MEMORY_VIEW_STORAGE_KEY = 'memory.view';

interface MemoryViewState {
  /** The sidebar's folded sections. A preference, so it survives a restart. */
  folded: TargetKind[];
  toggleFolded: (kind: TargetKind) => void;
  /**
   * The projects, courses and spaces memories were given to since the app
   * opened, latest first. Not kept longer: it would grow into a second full list.
   */
  recent: ScopeValue[];
  used: (value: ScopeValue) => void;
}

export const useMemoryViewStore = create<MemoryViewState>()(
  persist(
    (set) => ({
      folded: [],
      toggleFolded: (kind) =>
        set(({ folded }) => ({
          folded: folded.includes(kind) ? folded.filter((each) => each !== kind) : [...folded, kind],
        })),
      recent: [],
      used: (value) => set(({ recent }) => ({ recent: [value, ...recent.filter((each) => each !== value)] })),
    }),
    {
      name: MEMORY_VIEW_STORAGE_KEY,
      version: 1,
      partialize: ({ folded }) => ({ folded }),
      // Storage is read as untrusted on every launch: only known sections are taken from it.
      merge: (stored, current) => {
        const folded = (stored as { folded?: unknown } | null)?.folded;
        return {
          ...current,
          folded: Array.isArray(folded)
            ? TARGET_KINDS.map(({ kind }) => kind).filter((kind) => folded.includes(kind))
            : current.folded,
        };
      },
    },
  ),
);
