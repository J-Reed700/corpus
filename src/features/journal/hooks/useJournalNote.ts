import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { useQuery, useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { createNoteSaveQueue } from '@/features/journal/api/noteSaveQueue';
import {
  WORKSPACE_NOTES_QUERY_KEY,
  workspaceNotesQueryOptions,
} from '@/features/journal/api/queries';
import { isConflict, isNotFound } from '@/lib/contracts/apiResult';
import { awaitPendingNoteFlushes, useNoteAutosave } from '@/shared/notes/useNoteAutosave';
import type { WorkspaceNote } from '@/types/api/dailyNotes';
import { unwrapApiResult } from '@/types/api/result';

import {
  defaultJournalTitle,
  nowIso,
  rememberedJournalPageId,
  rememberNoteId,
  sortPages,
  UNTITLED_PAGE,
} from './journalNoteStorage';
import { useJournalPageMutations } from './useJournalPageMutations';

export { defaultJournalTitle, rememberedJournalPageId, UNTITLED_PAGE };

/** Why a draft can never be saved over its page: the page is newer, or gone. */
export type DraftBlock = 'changed' | 'deleted';

export interface UseJournalNoteResult {
  activeNote: WorkspaceNote | null;
  /** Every page in the workspace, most recently updated first. */
  pages: WorkspaceNote[];
  isLoadingNote: boolean;
  loadError: string | null;
  saveError: string | null;
  /** Set while retrying the save cannot work and the user has to choose. */
  draftBlock: DraftBlock | null;
  hasPendingChanges: boolean;
  isSavingNow: boolean;
  updateNote: (updater: (note: WorkspaceNote) => WorkspaceNote) => void;
  saveNow: () => Promise<boolean>;
  /** Drops the draft and opens what is saved. */
  discardDraft: () => Promise<void>;
  /** Keeps the draft by giving it a page of its own; the saved page stays as it is. */
  saveDraftAsNewPage: () => Promise<boolean>;
  deleteActiveNote: () => Promise<boolean>;
  /** Opens a page, flushing any unsaved edits on the one being left. */
  selectPage: (noteId: string) => Promise<void>;
  /** Creates a page and opens it. */
  createPage: (title: string) => Promise<WorkspaceNote | null>;
  /** Renames any page, open or not. */
  renamePage: (noteId: string, title: string) => Promise<boolean>;
  /** Deletes any page. Deleting the open one opens the next most recent. */
  deletePage: (noteId: string) => Promise<boolean>;
  /** Re-reads the page list (after a synthesis writes one, say). */
  refreshPages: () => Promise<WorkspaceNote[]>;
}

const DEBOUNCE_MS = 450;

/**
 * Deduplicates concurrent empty-journal bootstrap creations per API instance
 * and space ID (e.g. React StrictMode double-mount or rapid prop updates).
 */
const bootstrapCreatesByApi = new WeakMap<object, Map<string, Promise<WorkspaceNote>>>();

function getOrCreateBootstrapNote(
  api: ReturnType<typeof useApi>,
  journalSpaceId: string,
): Promise<WorkspaceNote> {
  let bySpace = bootstrapCreatesByApi.get(api);
  if (!bySpace) {
    bySpace = new Map();
    bootstrapCreatesByApi.set(api, bySpace);
  }
  const existing = bySpace.get(journalSpaceId);
  if (existing) return existing;
  const created = api
    .createWorkspaceNote(UNTITLED_PAGE, journalSpaceId)
    .then(unwrapApiResult)
    .finally(() => {
      if (bySpace.get(journalSpaceId) === created) {
        bySpace.delete(journalSpaceId);
      }
    });
  bySpace.set(journalSpaceId, created);
  return created;
}

/**
 * Owns the per-journal notebook WorkspaceNote lifecycle: fresh load after any
 * settling unmount flush, debounced autosave via `useNoteAutosave`, and page
 * mutations.
 */
export function useJournalNote(options: {
  journalSpaceId: string | null;
  journalName: string | null;
  /** A page to open on arrival (`?noteId=…`). Applied once, then the user owns
   *  the selection — the same rule the reference inbox follows. */
  requestedNoteId?: string | null;
}): UseJournalNoteResult {
  const api = useApi();
  const { journalSpaceId, journalName, requestedNoteId = null } = options;

  const [activeNoteState, setActiveNote] = useState<WorkspaceNote | null>(null);
  const [isLoadingNote, setIsLoadingNote] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [draftBlock, setDraftBlock] = useState<DraftBlock | null>(null);
  const [hasPendingChanges, setHasPendingChanges] = useState(false);
  const [isSavingNow, setIsSavingNow] = useState(false);

  const noteRef = useRef<WorkspaceNote | null>(null);
  const activeNoteSpaceIdRef = useRef<string | null>(null);
  const currentSpaceIdRef = useRef<string | null>(journalSpaceId);
  currentSpaceIdRef.current = journalSpaceId;
  const journalNameRef = useRef<string | null>(journalName);
  journalNameRef.current = journalName;
  const saveTargetSpaceOverrideRef = useRef<string | null | undefined>(undefined);
  const pagesRef = useRef<WorkspaceNote[]>([]);
  const dirtyRef = useRef<boolean>(false);
  const appliedRequestRef = useRef<string | null>(null);
  const selectionSeqRef = useRef<number>(0);
  const deletedIdsRef = useRef<Set<string>>(new Set());
  // A journal switch held back by a draft that would not save. The save that
  // finally takes it asks for the load again.
  const switchHeldRef = useRef(false);
  const [loadAttempt, setLoadAttempt] = useState(0);

  const persistQueue = useRef(createNoteSaveQueue(api));
  const queryClient = useQueryClient();
  const pagesQuery = useQuery({
    ...workspaceNotesQueryOptions(journalSpaceId ?? undefined, api),
    enabled: Boolean(journalSpaceId),
  });
  const pages = useMemo(
    () => sortPages(pagesQuery.data ?? []),
    [pagesQuery.data],
  );
  pagesRef.current = pages;

  // Derive the clean note directly from `pagesQuery` so external captures and
  // vault imports reflect immediately without a secondary state-sync effect; an
  // unsaved draft keeps its own revision so the backend can detect conflicts.
  const activeNote = useMemo(() => {
    if (!activeNoteState) return null;
    if (hasPendingChanges || activeNoteSpaceIdRef.current !== journalSpaceId) {
      return activeNoteState;
    }
    const fresh = pages.find((page) => page.id === activeNoteState.id);
    return fresh && fresh.revision > activeNoteState.revision ? fresh : activeNoteState;
  }, [activeNoteState, hasPendingChanges, journalSpaceId, pages]);

  if (!dirtyRef.current && activeNote && noteRef.current?.id === activeNote.id) {
    noteRef.current = activeNote;
  }

  const setPagesForSpace = useCallback(
    (
      targetSpaceId: string | null | undefined,
      update: WorkspaceNote[] | ((current: WorkspaceNote[]) => WorkspaceNote[]),
    ) => {
      queryClient.setQueryData<WorkspaceNote[]>(
        workspaceNotesQueryOptions(targetSpaceId ?? undefined, api).queryKey,
        (current) => {
          const next =
            typeof update === 'function' ? update(current ?? []) : update;
          if ((targetSpaceId ?? null) === currentSpaceIdRef.current) {
            pagesRef.current = next;
          }
          return next;
        },
      );
    },
    [api, queryClient],
  );

  const persistActiveNote = useCallback(async (): Promise<boolean> => {
    const snapshot = noteRef.current;
    if (!snapshot || !dirtyRef.current || deletedIdsRef.current.has(snapshot.id)) return true;
    // Capture the source space before awaiting so a space switch cannot write
    // this note into the newly selected space's cache.
    const targetSpaceId =
      saveTargetSpaceOverrideRef.current !== undefined
        ? saveTargetSpaceOverrideRef.current
        : (activeNoteSpaceIdRef.current ?? snapshot.journalId ?? currentSpaceIdRef.current);
    try {
      const saved = await persistQueue.current(snapshot);
      // A response acknowledges only the snapshot sent. Typing while IPC is
      // pending must remain dirty and must never be replaced by that response.
      if (noteRef.current === snapshot) {
        setSaveError(null);
        setDraftBlock(null);
        dirtyRef.current = false;
        setHasPendingChanges(false);
        setActiveNote(saved);
        noteRef.current = saved;
        if (switchHeldRef.current) {
          switchHeldRef.current = false;
          setLoadAttempt((attempt) => attempt + 1);
        }
      }
      // Keep the sidebar's page list honest: a save moves the page to the top of
      // "most recently updated" and may have renamed it, unless it was deleted.
      if (!deletedIdsRef.current.has(saved.id)) {
        setPagesForSpace(targetSpaceId, (current) =>
          sortPages(
            current.some((page) => page.id === saved.id)
              ? current.map((page) => (page.id === saved.id ? saved : page))
              : [...current, saved],
          ),
        );
      }
      await queryClient.invalidateQueries({
        queryKey: WORKSPACE_NOTES_QUERY_KEY,
      });
      return true;
    } catch (error: unknown) {
      // The page may have been switched while this save was under way.
      if (noteRef.current?.id !== snapshot.id) return false;
      if (isConflict(error)) {
        setDraftBlock('changed');
        setSaveError('This page changed outside this editor. Your draft is not saved yet.');
      } else if (isNotFound(error)) {
        setDraftBlock('deleted');
        setSaveError('This page was deleted outside this editor. Your draft is not saved yet.');
      } else {
        setSaveError(error instanceof Error ? error.message : 'Could not save this page.');
      }
      return false;
    }
  }, [queryClient, setPagesForSpace]);

  const autosave = useNoteAutosave({
    delayMs: DEBOUNCE_MS,
    hasUnsavedChanges: () => {
      const note = noteRef.current;
      return dirtyRef.current && note !== null && !deletedIdsRef.current.has(note.id);
    },
    onSave: persistActiveNote,
    registerGlobalFlush: true,
    flushOnHideAndUnload: true,
    flushOnUnmount: true,
    trackCrossMount: true,
  });

  const saveNow = useCallback(
    async (sourceSpaceId?: string | null): Promise<boolean> => {
      if (!dirtyRef.current || !noteRef.current) return true;
      setIsSavingNow(true);
      const previousOverride = saveTargetSpaceOverrideRef.current;
      if (sourceSpaceId !== undefined) {
        saveTargetSpaceOverrideRef.current = sourceSpaceId;
      }
      try {
        return await autosave.flush();
      } finally {
        saveTargetSpaceOverrideRef.current = previousOverride;
        setIsSavingNow(false);
      }
    },
    [autosave],
  );

  const updateNote = useCallback(
    (updater: (note: WorkspaceNote) => WorkspaceNote) => {
      const current = noteRef.current;
      if (!current) return;
      const updated = { ...updater(current), updatedAt: nowIso() };
      noteRef.current = updated;
      setActiveNote(updated);

      dirtyRef.current = true;
      setHasPendingChanges(true);
      autosave.schedule();
    },
    [autosave],
  );

  const discardDraft = useCallback(async (): Promise<void> => {
    autosave.cancelTimer();
    await autosave.drain();
    autosave.cancelTimer();
    dirtyRef.current = false;
    setHasPendingChanges(false);
    setSaveError(null);
    setDraftBlock(null);
    setLoadAttempt((attempt) => attempt + 1);
  }, [autosave]);

  const saveDraftAsNewPage = useCallback(async (): Promise<boolean> => {
    const blocked = noteRef.current;
    if (!blocked) return false;
    autosave.cancelTimer();
    await autosave.drain();
    const spaceId = activeNoteSpaceIdRef.current ?? blocked.journalId ?? undefined;
    const title = `${blocked.title} (my draft)`;
    const created = await api.createWorkspaceNote(title, spaceId);
    if (!created.ok) {
      setSaveError(created.error);
      return false;
    }
    const draft = noteRef.current;
    if (draft?.id !== blocked.id) return false;
    // The editor moves to the new page with everything typed so far, so the
    // ordinary save writes it, including anything typed from here on.
    const { id, revision, journalId, createdAt } = created.data;
    const moved = { ...draft, title, id, revision, journalId, createdAt };
    noteRef.current = moved;
    selectionSeqRef.current += 1;
    if (spaceId) rememberNoteId(spaceId, id);
    setActiveNote(moved);
    setSaveError(null);
    setDraftBlock(null);
    dirtyRef.current = true;
    setHasPendingChanges(true);
    return saveNow();
  }, [api, autosave, saveNow]);

  useEffect(() => {
    let cancelled = false;
    selectionSeqRef.current += 1;
    switchHeldRef.current = false;

    const load = async () => {
      // Renaming or changing journal scope can retrigger this effect while
      // the current editor still owns a draft. Capture the source space before
      // flushing so the write updates space A's cache, never space B's.
      const sourceSpaceId = activeNoteSpaceIdRef.current;
      if (dirtyRef.current && noteRef.current) {
        const saved = await saveNow(sourceSpaceId);
        // Never silently discard unsaved edits when flushing fails — whether
        // staying in the same space or switching spaces. Keep the active draft
        // and error visible so the user can retry or copy their changes.
        if (!saved) {
          if (!cancelled) switchHeldRef.current = true;
          return;
        }
      }
      if (cancelled) return;
      if (!journalSpaceId) {
        setActiveNote(null);
        noteRef.current = null;
        activeNoteSpaceIdRef.current = null;
        dirtyRef.current = false;
        setHasPendingChanges(false);
        setSaveError(null);
        setDraftBlock(null);
        setIsLoadingNote(false);
        return;
      }

      setIsLoadingNote(true);
      setLoadError(null);

      // Await any unmount/navigation flush from a previous editor instance
      // before fetching fresh (`staleTime: 0`) so reopening `/journals` never
      // hydrates a pre-flush revision.
      await awaitPendingNoteFlushes();
      if (cancelled) return;

      const allPages = sortPages(
        await queryClient.fetchQuery({
          ...workspaceNotesQueryOptions(journalSpaceId, api),
          staleTime: 0,
        }),
      );
      if (cancelled) return;

      let target: WorkspaceNote | null = null;

      // A deep link ("open the page the synthesis just wrote") wins, once.
      if (requestedNoteId && requestedNoteId !== appliedRequestRef.current) {
        const requested =
          allPages.find((n) => n.id === requestedNoteId) ?? null;
        if (requested) {
          appliedRequestRef.current = requestedNoteId;
          target = requested;
        }
      }

      const storedNoteId = rememberedJournalPageId(journalSpaceId);
      if (!target && storedNoteId) {
        target = allPages.find((n) => n.id === storedNoteId) ?? null;
      }

      const currentJournalName = journalNameRef.current;
      if (!target && currentJournalName) {
        const expected = defaultJournalTitle(currentJournalName);
        target = allPages.find((n) => n.title.trim() === expected) ?? null;
      }

      // A journal with pages never needs another made for it: renaming the
      // journal, or its first page, used to mint a fresh "Journal · …" page here.
      if (!target && allPages.length > 0) {
        target = allPages[0];
      }

      if (!target) {
        target = await getOrCreateBootstrapNote(api, journalSpaceId);
        await queryClient.invalidateQueries({
          queryKey: WORKSPACE_NOTES_QUERY_KEY,
        });
        if (cancelled) return;
      }

      rememberNoteId(journalSpaceId, target.id);

      setActiveNote(target);
      noteRef.current = target;
      activeNoteSpaceIdRef.current = journalSpaceId;
      dirtyRef.current = false;
      setHasPendingChanges(false);
      setSaveError(null);
      setDraftBlock(null);
      setIsLoadingNote(false);
    };

    void load().catch((error: unknown) => {
      if (cancelled) return;
      setLoadError(
        error instanceof Error ? error.message : 'Could not load this journal.',
      );
      setIsLoadingNote(false);
    });

    return () => {
      cancelled = true;
      selectionSeqRef.current += 1;
    };
  }, [journalSpaceId, requestedNoteId, saveNow, queryClient, api, loadAttempt]);

  /** Makes `note` the page being edited, remembering it for this journal. */
  const openPage = useCallback(
    (note: WorkspaceNote) => {
      selectionSeqRef.current += 1;
      switchHeldRef.current = false;
      if (journalSpaceId) rememberNoteId(journalSpaceId, note.id);
      autosave.cancelTimer();
      setActiveNote(note);
      noteRef.current = note;
      activeNoteSpaceIdRef.current = journalSpaceId;
      dirtyRef.current = false;
      setHasPendingChanges(false);
      setSaveError(null);
      setDraftBlock(null);
    },
    [autosave, journalSpaceId],
  );

  const mutations = useJournalPageMutations({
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
    cancelAutosave: autosave.cancelTimer,
    drainSaves: autosave.drain,
  });

  return {
    activeNote,
    pages,
    isLoadingNote,
    loadError,
    saveError,
    draftBlock,
    hasPendingChanges,
    isSavingNow,
    updateNote,
    saveNow,
    discardDraft,
    saveDraftAsNewPage,
    ...mutations,
  };
}
