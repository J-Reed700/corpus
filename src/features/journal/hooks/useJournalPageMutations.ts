import { useCallback, type MutableRefObject } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import {
  WORKSPACE_NOTES_QUERY_KEY,
  workspaceNotesQueryOptions,
} from '@/features/journal/api/queries';
import type { WorkspaceNote } from '@/types/api/dailyNotes';

import { rememberNoteId, sortPages, UNTITLED_PAGE } from './journalNoteStorage';

export interface UseJournalPageMutationsOptions {
  journalSpaceId: string | null;
  noteRef: MutableRefObject<WorkspaceNote | null>;
  activeNoteSpaceIdRef: MutableRefObject<string | null>;
  currentSpaceIdRef: MutableRefObject<string | null>;
  pagesRef: MutableRefObject<WorkspaceNote[]>;
  dirtyRef: MutableRefObject<boolean>;
  selectionSeqRef: MutableRefObject<number>;
  /** Pages deleted here, which a save still on its way must not bring back. */
  deletedIdsRef: MutableRefObject<Set<string>>;
  setActiveNote: (note: WorkspaceNote | null) => void;
  setLoadError: (error: string | null) => void;
  setSaveError: (error: string | null) => void;
  setHasPendingChanges: (pending: boolean) => void;
  setPagesForSpace: (
    targetSpaceId: string | null | undefined,
    update: WorkspaceNote[] | ((current: WorkspaceNote[]) => WorkspaceNote[]),
  ) => void;
  openPage: (note: WorkspaceNote) => void;
  updateNote: (updater: (note: WorkspaceNote) => WorkspaceNote) => void;
  saveNow: (sourceSpaceId?: string | null) => Promise<boolean>;
  cancelAutosave: () => void;
  drainSaves: () => Promise<void>;
}

/**
 * CRUD and navigation operations for pages in a journal: refreshing the list,
 * switching pages safely, creating, renaming, and deleting pages.
 */
export function useJournalPageMutations({
  journalSpaceId,
  noteRef,
  activeNoteSpaceIdRef,
  currentSpaceIdRef,
  pagesRef,
  dirtyRef,
  selectionSeqRef,
  deletedIdsRef,
  setActiveNote,
  setLoadError,
  setSaveError,
  setHasPendingChanges,
  setPagesForSpace,
  openPage,
  updateNote,
  saveNow,
  cancelAutosave,
  drainSaves,
}: UseJournalPageMutationsOptions) {
  const api = useApi();
  const queryClient = useQueryClient();

  const refreshPages = useCallback(async (): Promise<WorkspaceNote[]> => {
    if (!journalSpaceId) return pagesRef.current;
    try {
      return sortPages(
        await queryClient.fetchQuery({
          ...workspaceNotesQueryOptions(journalSpaceId, api),
          staleTime: 0,
        }),
      );
    } catch (error) {
      setLoadError(
        error instanceof Error
          ? error.message
          : 'Could not refresh this journal.',
      );
      return pagesRef.current;
    }
  }, [api, journalSpaceId, pagesRef, queryClient, setLoadError]);

  const selectPage = useCallback(
    async (noteId: string): Promise<void> => {
      if (noteRef.current?.id === noteId) return;
      const requestSeq = ++selectionSeqRef.current;
      // When the save below also releases a held-back journal switch, that load
      // takes over from this one and opens the remembered page.
      if (journalSpaceId && activeNoteSpaceIdRef.current !== journalSpaceId) {
        rememberNoteId(journalSpaceId, noteId);
      }
      // Leaving a page must not drop its unsaved edits.
      if (!(await saveNow())) return;
      if (selectionSeqRef.current !== requestSeq) return;
      // The page may have been written since it was listed (a synthesis, a
      // capture), so read it fresh rather than trusting the cached copy.
      const fresh = await refreshPages();
      if (selectionSeqRef.current !== requestSeq) return;
      const target = fresh.find((page) => page.id === noteId) ?? null;
      if (!target) {
        setSaveError('That page is no longer here.');
        return;
      }
      if (!(await saveNow())) return;
      if (selectionSeqRef.current !== requestSeq) return;
      openPage(target);
    },
    [activeNoteSpaceIdRef, journalSpaceId, noteRef, openPage, refreshPages, saveNow, selectionSeqRef, setSaveError],
  );

  const createPage = useCallback(
    async (title: string): Promise<WorkspaceNote | null> => {
      const targetSpaceId = journalSpaceId;
      if (!(await saveNow(targetSpaceId))) return null;
      const created = await api.createWorkspaceNote(
        title,
        targetSpaceId ?? undefined,
      );
      if (!created.ok) {
        setSaveError(created.error);
        return null;
      }
      setPagesForSpace(targetSpaceId, (current) =>
        sortPages([...current, created.data]),
      );
      if (!(await saveNow(targetSpaceId))) return null;
      if (currentSpaceIdRef.current === targetSpaceId) {
        openPage(created.data);
      }
      await queryClient.invalidateQueries({
        queryKey: WORKSPACE_NOTES_QUERY_KEY,
      });
      return created.data;
    },
    [api, currentSpaceIdRef, journalSpaceId, openPage, queryClient, saveNow, setPagesForSpace, setSaveError],
  );

  const renamePage = useCallback(
    async (noteId: string, title: string): Promise<boolean> => {
      const targetSpaceId = journalSpaceId;
      const next = title.trim() || UNTITLED_PAGE;
      if (noteRef.current?.id === noteId) {
        if (noteRef.current.title === next) return true;
        updateNote((note) => ({ ...note, title: next }));
        return saveNow(targetSpaceId);
      }
      const page = pagesRef.current.find(
        (candidate) => candidate.id === noteId,
      );
      if (!page) return false;
      if (page.title === next) return true;
      const result = await api.updateWorkspaceNote({
        ...page,
        title: next,
      });
      if (!result.ok) {
        setSaveError(result.error);
        return false;
      }
      setPagesForSpace(targetSpaceId, (current) =>
        sortPages(
          current.map((candidate) =>
            candidate.id === noteId ? result.data : candidate,
          ),
        ),
      );
      await queryClient.invalidateQueries({
        queryKey: WORKSPACE_NOTES_QUERY_KEY,
      });
      return true;
    },
    [api, journalSpaceId, noteRef, pagesRef, queryClient, saveNow, setPagesForSpace, setSaveError, updateNote],
  );

  const deletePage = useCallback(
    async (noteId: string): Promise<boolean> => {
      const targetSpaceId = journalSpaceId;
      const wasOpen = noteRef.current?.id === noteId;
      if (wasOpen) {
        selectionSeqRef.current += 1;
        // Only the open page has a pending autosave; deleting another keeps it.
        cancelAutosave();
      }
      // Drain any in-flight save before deleting so an older write cannot
      // resolve after deletion and re-insert the deleted page into cache.
      await drainSaves();
      const result = await api.deleteWorkspaceNote(noteId);
      if (!result.ok) {
        setSaveError(result.error);
        return false;
      }
      deletedIdsRef.current.add(noteId);
      let remaining: WorkspaceNote[] = [];
      setPagesForSpace(targetSpaceId, (current) => {
        remaining = current.filter((page) => page.id !== noteId);
        return remaining;
      });
      if (wasOpen && currentSpaceIdRef.current === targetSpaceId) {
        dirtyRef.current = false;
        setHasPendingChanges(false);
        const next = remaining[0] ?? null;
        if (next) {
          openPage(next);
        } else {
          setActiveNote(null);
          noteRef.current = null;
          activeNoteSpaceIdRef.current = null;
        }
      }
      await queryClient.invalidateQueries({
        queryKey: WORKSPACE_NOTES_QUERY_KEY,
      });
      return true;
    },
    [
      activeNoteSpaceIdRef,
      api,
      cancelAutosave,
      currentSpaceIdRef,
      deletedIdsRef,
      dirtyRef,
      drainSaves,
      journalSpaceId,
      noteRef,
      openPage,
      queryClient,
      selectionSeqRef,
      setActiveNote,
      setHasPendingChanges,
      setPagesForSpace,
      setSaveError,
    ],
  );

  const deleteActiveNote = useCallback(async (): Promise<boolean> => {
    const current = noteRef.current;
    if (!current) return false;
    const targetSpaceId = activeNoteSpaceIdRef.current ?? journalSpaceId;
    selectionSeqRef.current += 1;
    cancelAutosave();
    await drainSaves();
    const result = await api.deleteWorkspaceNote(current.id);
    if (!result.ok) {
      setSaveError(result.error);
      return false;
    }
    deletedIdsRef.current.add(current.id);
    if (noteRef.current?.id === current.id) {
      dirtyRef.current = false;
      setHasPendingChanges(false);
      setActiveNote(null);
      noteRef.current = null;
      activeNoteSpaceIdRef.current = null;
    }
    setPagesForSpace(targetSpaceId, (items) =>
      items.filter((page) => page.id !== current.id),
    );
    await queryClient.invalidateQueries({
      queryKey: WORKSPACE_NOTES_QUERY_KEY,
    });
    return true;
  }, [
    activeNoteSpaceIdRef,
    api,
    cancelAutosave,
    deletedIdsRef,
    dirtyRef,
    drainSaves,
    journalSpaceId,
    noteRef,
    queryClient,
    selectionSeqRef,
    setActiveNote,
    setHasPendingChanges,
    setPagesForSpace,
    setSaveError,
  ]);

  return {
    refreshPages,
    selectPage,
    createPage,
    renamePage,
    deletePage,
    deleteActiveNote,
  };
}
