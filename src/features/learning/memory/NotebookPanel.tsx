import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { useMutation, useQueryClient } from '@tanstack/react-query';
import { BookOpen, ExternalLink, LoaderCircle, PencilLine, RotateCcw } from 'lucide-react';

import { TiptapEditor } from '@/components/TiptapEditor';
import { SaveStatus } from '@/components/ui/display/SaveStatus';
import { useApi } from '@/contexts/ApiContext';
import { createNoteSaveQueue, WORKSPACE_NOTES_QUERY_KEY } from '@/features/journal/shell';
import { HandwrittenSynthesisTools } from '@/features/learning/memory/HandwrittenSynthesisTools';
import { editedNote, noteEditState, type NoteText, type NotebookDrafts } from '@/features/learning/memory/notebookDrafts';
import { useEnsureLearningLessonNote } from '@/features/learning/memory/useLearningMemory';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import type { LearningMemoryDto, LearningProgramDto, WorkspaceNoteDto } from '@/lib/bindings';
import { flushPendingSaves } from '@/lib/lifecycle/pendingSaves';
import { useNoteAutosave } from '@/shared/notes/useNoteAutosave';
import { learningMemoryKey } from '@/shared/queryKeys/learningQueryKeys';

/** How long the learner pauses before an edit saves. */
const NOTE_SAVE_PAUSE_MS = 750;

/** The saved note moved on under an unsaved edit: the learner keeps their words or takes the saved note. */
function NoteConflict({ onKeepMine, onUseSaved }: { onKeepMine: () => void; onUseSaved: () => void }) {
  return <span role="alert" className="inline-flex flex-wrap items-center gap-2 text-warning-fg">
    This note changed after you began editing it.
    <button type="button" onClick={onUseSaved} className="text-accent underline">Use the saved note</button>
    <button type="button" onClick={onKeepMine} className="text-accent underline">Keep my version</button>
  </span>;
}

export function NotebookPanel({ enabled, program, lessonId, memory, memoryLoading, memoryError, onRetryMemory, drafts, compact = false, onOpenNotebook }: {
  program: LearningProgramDto; lessonId?: string; memory: LearningMemoryDto | undefined; memoryLoading: boolean; memoryError?: string;
  onRetryMemory: () => void; drafts: NotebookDrafts; enabled: boolean;
  compact?: boolean; onOpenNotebook?: () => void;
}) {
  const api = useApi();
  const navigate = useAppNavigate();
  const ensure = useEnsureLearningLessonNote();
  const client = useQueryClient();
  const saveQueue = useMemo(() => createNoteSaveQueue(api), [api]);
  const startedEnsure = useRef(new Set<string>());
  const savedNotesRef = useRef(new Map<string, WorkspaceNoteDto>());
  const latest = useRef({ memory, drafts });
  const [noteMode, setNoteMode] = useState<'typed' | 'split' | 'handwritten'>('typed');
  const [marginOpen, setMarginOpen] = useState(false);

  useLayoutEffect(() => {
    latest.current = { memory, drafts };
  }, [drafts, memory]);

  const currentLesson = program.modules.flatMap((module) => module.lessons).find((lesson) => lesson.id === lessonId);
  const lessonSourceIds = new Set(currentLesson?.blocks.flatMap((block) => block.sourceIds) ?? []);
  const lessonSources = program.sources.filter((source) => lessonSourceIds.has(source.id));
  const noteItem = memory?.lessonNotes?.find((item) => item.lessonId === lessonId);
  const note = noteItem?.note;
  const key = `${program.summary.id}:${lessonId ?? 'none'}`;
  const noteState = note ? noteEditState(note, drafts.edits[key]) : undefined;
  const title = noteState?.text.title ?? '';
  const content = noteState?.text.content ?? '';
  const write = (text: NoteText) => { if (note) drafts.write(key, note, text); };

  const save = useMutation({
    mutationFn: ({ snapshot }: { key: string; snapshot: WorkspaceNoteDto }) => saveQueue(snapshot),
    onSuccess: async (updated, { key: savedKey }) => {
      savedNotesRef.current.set(savedKey, updated);
      client.setQueryData<LearningMemoryDto>(learningMemoryKey(program.summary.id), (current) => current && ({
        ...current,
        lessonNotes: current.lessonNotes.map((item) => item.note.id === updated.id ? { ...item, note: updated } : item),
      }));
      drafts.settle(savedKey, updated);
      await client.invalidateQueries({ queryKey: WORKSPACE_NOTES_QUERY_KEY });
    },
  });
  const saveNoteAsync = save.mutateAsync;
  const resetSave = save.reset;

  useEffect(() => {
    resetSave();
  }, [key, resetSave]);

  useEffect(() => {
    if (!enabled || (compact && !marginOpen) || !lessonId || program.summary.status !== 'active' || !memory || note || memoryLoading) return;
    if (startedEnsure.current.has(key)) return;
    startedEnsure.current.add(key);
    ensure.mutate({ programId: program.summary.id, lessonId });
  }, [enabled, compact, marginOpen, ensure, key, lessonId, memory, memoryLoading, note, program.summary.id, program.summary.status]);

  const unsaved = noteState?.kind === 'unsaved' ? noteState.edit : undefined;
  const conflict = noteState?.kind === 'conflict';
  const titleMissing = Boolean(note && !title.trim());

  const collectPendingNotes = useCallback((): {
    blocked: boolean;
    items: Array<{ key: string; snapshot: WorkspaceNoteDto }>;
  } => {
    const latestMemory = latest.current.memory;
    if (!latestMemory) return { blocked: false, items: [] };
    let blocked = false;
    const items: Array<{ key: string; snapshot: WorkspaceNoteDto }> = [];
    for (const item of latestMemory.lessonNotes ?? []) {
      const draftKey = `${program.summary.id}:${item.lessonId}`;
      const edit = latest.current.drafts.edits[draftKey];
      if (!edit) continue;
      const acknowledged = savedNotesRef.current.get(draftKey);
      const effectiveNote =
        acknowledged && acknowledged.revision >= item.note.revision ? acknowledged : item.note;
      // If our in-flight save already wrote this exact text before React re-rendered
      // `drafts.settle`, treat it as settled so flush never sends a duplicate write.
      if (edit.text.title.trim() === effectiveNote.title && edit.text.content === effectiveNote.content) {
        continue;
      }
      const state = noteEditState(item.note, edit);
      if (state.kind === 'saved') continue;
      // A conflict waits for the learner to choose; saving it would write over the note.
      if (state.kind === 'conflict' || !state.text.title.trim()) {
        blocked = true;
        continue;
      }
      const snapshot =
        acknowledged && acknowledged.revision > item.note.revision
          ? {
              ...effectiveNote,
              title: state.edit.text.title.trim(),
              content: state.edit.text.content,
              revision: effectiveNote.revision,
            }
          : editedNote(item.note, state.edit);
      items.push({ key: draftKey, snapshot });
    }
    return { blocked, items };
  }, [program.summary.id]);

  const persistPendingNotes = useCallback(async (): Promise<boolean> => {
    const { blocked, items } = collectPendingNotes();
    for (const item of items) {
      try {
        await saveNoteAsync(item);
      } catch {
        return false;
      }
    }
    return !blocked;
  }, [collectPendingNotes, saveNoteAsync]);

  const autosave = useNoteAutosave({
    delayMs: NOTE_SAVE_PAUSE_MS,
    hasUnsavedChanges: () => {
      const { blocked, items } = collectPendingNotes();
      return blocked || items.length > 0;
    },
    onSave: persistPendingNotes,
    registerGlobalFlush: true,
    trackCrossMount: true,
  });

  const saveCurrent = () => {
    if (!note || !unsaved || !title.trim()) return;
    void autosave.flush();
  };
  const conflictActions = note && (
    <NoteConflict
      onUseSaved={() => { resetSave(); drafts.drop(key); }}
      onKeepMine={() => { resetSave(); drafts.rebase(key, note); }}
    />
  );

  useEffect(() => {
    if (!unsaved || !note || !unsaved.text.title.trim()) {
      autosave.cancelTimer();
      return;
    }
    autosave.schedule();
  }, [autosave, key, note, unsaved]);

  const retryEnsure = () => {
    if (!lessonId) return;
    startedEnsure.current.add(key);
    ensure.mutate({ programId: program.summary.id, lessonId });
  };

  if (compact) return <section className="studio-margin-notebook" aria-label="Lesson margin notebook">
    <div className="studio-margin-heading"><h3>Notebook</h3><button type="button" onClick={onOpenNotebook} className="studio-notebook-open">Open notebook <ExternalLink size={12} /></button></div>
    {memoryError && !memory ? <div className="studio-note-empty"><p role="alert">Notes could not load: {memoryError}</p><button type="button" onClick={onRetryMemory}>Retry</button></div>
      : ensure.isError && !note ? <div className="studio-note-empty"><p role="alert">Notes could not open: {ensure.error.message}</p><button type="button" onClick={retryEnsure}>Retry</button></div>
        : note ? <>
          <textarea aria-label="Lesson margin notes" value={content} onChange={(event) => write({ title, content: event.target.value })} placeholder="What stands out? Put the idea in your own words…" />
          <div className="studio-note-status">{conflict ? conflictActions : titleMissing ? <span role="alert">Add a page title in Notebook to save these notes.</span> : save.isError ? <><span role="alert">Could not save: {save.error.message}</span>{Boolean(unsaved) && <button type="button" onClick={saveCurrent} className="text-accent underline">Retry save</button>}</> : <SaveStatus state={save.isPending ? 'saving' : unsaved ? 'unsaved' : 'saved'} savedLabel="Saved to Journal" unsavedLabel="Unsaved changes · saves after you pause" />}</div>
        </> : memoryLoading || marginOpen ? <p role="status" className="studio-note-empty">Opening your lesson notes…</p>
          : <div className="studio-note-empty"><p>Keep a question, a connection, or an explanation in your own words.</p><button type="button" onClick={() => setMarginOpen(true)}><PencilLine size={13} /> Add a lesson note</button></div>}
  </section>;

  if (program.summary.status === 'draft') return <div className="rounded-xl border border-dashed border-border-default bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Notebook opens with an accepted program</h3><p className="mt-2 max-w-xl text-sm leading-6 text-text-secondary">Accept this outline first. Studio will then create one canonical, lesson-linked Journal page when you open a lesson’s notebook.</p></div>;
  if (!lessonId) return <div className="rounded-xl border border-dashed border-border-default bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Choose a lesson for your notebook</h3><p className="mt-2 text-sm text-text-secondary">Select a lesson in the Lessons view to open its linked writing page.</p></div>;
  if (memoryLoading && !memory) return <div role="status" className="rounded-xl border border-border-subtle bg-surface p-8 text-sm text-text-muted shadow-sm"><LoaderCircle size={15} className="mr-2 inline animate-spin" />Opening lesson notebook…</div>;
  if (memoryError && !memory) return <div className="rounded-xl border border-danger/25 bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Notebook could not load</h3><p role="alert" className="mt-2 text-sm text-danger-fg">{memoryError}</p><button type="button" onClick={onRetryMemory} className="mt-4 rounded-lg border border-border-default bg-surface px-4 py-2 text-sm shadow-control">Retry</button></div>;
  if (ensure.isError && !note) return <div className="rounded-xl border border-danger/25 bg-surface p-8 shadow-sm"><h3 className="font-sans text-lg font-semibold tracking-[-0.02em] text-text-primary">Lesson page could not be created</h3><p role="alert" className="mt-2 text-sm text-danger-fg">{ensure.error.message}</p><button type="button" onClick={retryEnsure} className="mt-4 inline-flex items-center gap-2 rounded-lg border border-border-default bg-surface px-4 py-2 text-sm shadow-control"><RotateCcw size={14} /> Retry</button></div>;
  if (!note) return <div role="status" className="rounded-xl border border-border-subtle bg-surface p-8 text-sm text-text-muted shadow-sm"><LoaderCircle size={15} className="mr-2 inline animate-spin" />Creating your lesson page…</div>;

  const query = new URLSearchParams({ noteId: note.id });
  if (memory?.journalId) query.set('journalSpaceId', memory.journalId);
  const journalHref = `/journals?${query.toString()}`;
  const openJournal = async () => {
    const flushed = await flushPendingSaves();
    if (flushed) navigate(journalHref);
  };
  return <section className="overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm">
    <header className="flex flex-wrap items-center justify-between gap-4 border-b border-border-subtle px-6 py-4"><div><div className="flex items-center gap-2 text-xxs font-semibold uppercase tracking-[.16em] text-accent"><BookOpen size={14} /> Lesson notebook</div><h3 className="mt-0.5 font-sans text-lg font-semibold tracking-tight text-text-primary">A place to make the idea your own</h3></div><button type="button" disabled={titleMissing} onClick={() => void openJournal()} className="inline-flex h-8 items-center gap-2 rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-secondary shadow-control transition-colors hover:border-border-strong hover:bg-surface-raised hover:text-text-primary disabled:cursor-not-allowed disabled:opacity-50">Open full Journal <ExternalLink size={13} /></button></header>
    <div className="px-6 py-5 sm:px-8">
      <label htmlFor={`note-title-${lessonId}`} className="sr-only">Notebook page title</label>
      <input id={`note-title-${lessonId}`} value={title} onChange={(event) => write({ title: event.target.value, content })} className="w-full border-b border-border-subtle bg-transparent pb-2.5 font-serif text-2xl text-text-primary outline-hidden transition-colors focus:border-accent" />
      <div className="mt-5" hidden={noteMode === 'handwritten'}>
        <label className="mb-2 block text-xxs font-semibold uppercase tracking-[.12em] text-text-muted">Your notes</label>
        <div className="min-h-[260px] rounded-lg border border-border-subtle bg-bg/40 px-4 py-3 transition-colors focus-within:border-accent focus-within:ring-2 focus-within:ring-ring/20">
          {/* Keyed by page: undo must never bring another lesson's text here. */}
          <TiptapEditor key={note.id} value={content} onChange={(markdown) => write({ title, content: markdown })} ariaLabel="Your notes" placeholder="What stands out? What do you want to remember, question, or explain in your own words?" className="min-h-[240px] text-sm leading-7 text-text-primary" />
        </div>
      </div>
      <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-border-subtle pt-3">
        <span className="text-xxs font-semibold uppercase tracking-[.12em] text-text-muted">Input mode</span>
        <div role="group" aria-label="Notebook input mode" className="inline-flex flex-wrap items-center gap-0.5 rounded-lg border border-border-subtle bg-surface-sunken p-0.5 text-xs">
          <button
            type="button"
            aria-pressed={noteMode === 'typed'}
            onClick={() => setNoteMode('typed')}
            className={`inline-flex h-7 items-center rounded-md px-2.5 text-xs font-medium transition-colors ${
              noteMode === 'typed' ? 'bg-surface text-text-primary shadow-2xs' : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            Typed notes
          </button>
          <button
            type="button"
            aria-pressed={noteMode === 'split'}
            onClick={() => setNoteMode('split')}
            className={`inline-flex h-7 items-center rounded-md px-2.5 text-xs font-medium transition-colors ${
              noteMode === 'split' ? 'bg-surface text-text-primary shadow-2xs' : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            Split: Type + Sketch
          </button>
          <button
            type="button"
            aria-pressed={noteMode === 'handwritten'}
            onClick={() => setNoteMode('handwritten')}
            className={`inline-flex h-7 items-center rounded-md px-2.5 text-xs font-medium transition-colors ${
              noteMode === 'handwritten' ? 'bg-surface text-text-primary shadow-2xs' : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            Handwritten sketch
          </button>
        </div>
      </div>
      <HandwrittenSynthesisTools
        noteContent={content}
        sourceTexts={[...(currentLesson?.blocks.map((block) => block.body) ?? []), ...lessonSources.map((source) => source.excerpt)]}
        lessonKey={key}
        sketchpadOpen={noteMode !== 'typed'}
        onSketchpadOpenChange={(open) => setNoteMode((current) => (open ? (current === 'handwritten' ? 'handwritten' : 'split') : 'typed'))}
        onInsertSynthesis={(snippet) => write({ title, content: content ? `${content}\n\n${snippet}` : snippet })}
      />
      <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle pt-3"><div className="text-xs">{conflict ? conflictActions : titleMissing ? <span role="alert" className="text-warning-fg">Add a page title before saving or opening Journal.</span> : <SaveStatus state={save.isPending ? 'saving' : save.isError ? 'error' : unsaved ? 'unsaved' : 'saved'} error={save.error?.message} savedLabel="Saved to Journal" unsavedLabel="Unsaved changes · saves after you pause" /> }</div>{save.isError && Boolean(unsaved) && !titleMissing && !conflict && <button type="button" onClick={saveCurrent} className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-secondary shadow-control hover:border-border-strong hover:bg-surface-raised hover:text-text-primary"><RotateCcw size={13} /> Retry save</button>}<p className="ml-auto text-xxs text-text-muted">Lesson-linked canonical Journal page</p></div>
    </div>
  </section>;
}
