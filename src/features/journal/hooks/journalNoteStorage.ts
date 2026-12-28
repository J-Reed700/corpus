import type { WorkspaceNote } from '@/types/api/dailyNotes';

/** What a page is called until its writer names it. */
export const UNTITLED_PAGE = 'Untitled page';

export function nowIso(): string {
  return new Date().toISOString();
}

/** Title given to a journal's first page by earlier builds; shown as untitled. */
export function defaultJournalTitle(spaceName: string): string {
  return `Journal · ${spaceName}`;
}

function storageKeyFor(spaceId: string): string {
  return `journal.noteBySpace.${spaceId}`;
}

/**
 * Which page this journal was last on. A remembered selection is a UI
 * preference, not state the backend reads, so localStorage is the right home.
 */
export function rememberedJournalPageId(spaceId: string): string | null {
  try {
    return localStorage.getItem(storageKeyFor(spaceId))?.trim() || null;
  } catch {
    return null;
  }
}

export function rememberNoteId(spaceId: string, noteId: string): void {
  try {
    localStorage.setItem(storageKeyFor(spaceId), noteId);
  } catch {
    // Ignore localStorage failures in constrained environments.
  }
}

function timestamp(value: string): number {
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** Most recently updated first, with a total tie-break so it never reshuffles. */
export function sortPages(notes: WorkspaceNote[]): WorkspaceNote[] {
  return [...notes].sort((a, b) => {
    const delta = timestamp(b.updatedAt) - timestamp(a.updatedAt);
    if (delta !== 0) return delta;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
  });
}
