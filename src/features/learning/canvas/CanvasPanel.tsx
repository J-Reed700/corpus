import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { AlertCircle, ArrowDownToLine, Check, Clock3, FileJson2, ImageDown, LoaderCircle, Plus, Sparkles } from 'lucide-react';

import { useApi } from '@/contexts/ApiContext';
import { base64Of, canvasFile, type CanvasExportKind } from '@/features/learning/canvas/canvasFile';
import { CanvasRestoreDialog } from '@/features/learning/canvas/CanvasRestoreDialog';
import { createEmptyCanvasSceneJson } from '@/features/learning/canvas/canvasScene';
import { CanvasSidebar, formatCanvasTimestamp } from '@/features/learning/canvas/CanvasSidebar';
import type { CanvasSurfaceHandle } from '@/features/learning/canvas/CanvasSurface';
import DiagramTemplatesToolbar from '@/features/learning/canvas/DiagramTemplatesToolbar';
import { useCanvasSaveQueue } from '@/features/learning/canvas/useCanvasSaveQueue';
import { useCreateLearningCanvas, useCreateLearningCanvasSnapshot, useLearningCanvas, useRestoreLearningCanvasSnapshot } from '@/features/learning/canvas/useLearningCanvas';
import type {
  CreateLearningCanvasRequestDto,
  CreateLearningCanvasSnapshotRequestDto,
  JsonValue,
  LearningCanvasSnapshotDto,
  LearningLessonDto,
  RestoreLearningCanvasSnapshotRequestDto,
} from '@/lib/bindings';

import type { Theme } from '@excalidraw/excalidraw/element/types';

const LazyCanvasSurface = lazy(() => import('@/features/learning/canvas/CanvasSurface'));

function makeId() {
  return crypto.randomUUID();
}

export default function CanvasPanel({
  programId,
  lessonId,
  lessonTitle,
  theme,
  enabled,
  lesson,
}: {
  programId: string;
  lessonId?: string;
  lessonTitle: string;
  theme: Theme;
  enabled: boolean;
  lesson?: LearningLessonDto;
}) {
  const api = useApi();
  const query = useLearningCanvas(programId);
  const create = useCreateLearningCanvas();
  const checkpoint = useCreateLearningCanvasSnapshot();
  const restore = useRestoreLearningCanvasSnapshot();

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const surfaceRef = useRef<CanvasSurfaceHandle | null>(null);
  const createRetry = useRef<CreateLearningCanvasRequestDto | null>(null);
  const checkpointRetry = useRef<CreateLearningCanvasSnapshotRequestDto | null>(null);
  const restoreRetry = useRef<RestoreLearningCanvasSnapshotRequestDto | null>(null);

  const [createTitle, setCreateTitle] = useState('');
  const [createDescription, setCreateDescription] = useState('');
  const [creationOpen, setCreationOpen] = useState(false);
  const [imageBlocked, setImageBlocked] = useState(false);
  const [checkpointName, setCheckpointName] = useState('');
  const [confirmRestore, setConfirmRestore] = useState<LearningCanvasSnapshotDto | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [outlineOpen, setOutlineOpen] = useState(true);

  const workspace = query.data;
  const canvases = useMemo(() => workspace?.canvases ?? [], [workspace?.canvases]);
  const selected = canvases.find((canvas) => canvas.id === selectedId) ?? null;

  const clearCheckpointRetry = useCallback(() => {
    checkpointRetry.current = null;
  }, []);

  const {
    draft,
    revision,
    revisionRef,
    error,
    setError,
    conflict,
    sceneError,
    saveState,
    surfaceVersion,
    bumpSurfaceVersion,
    saveDraft,
    handleSceneChange,
    reportSceneError,
    applyLoadedCanvas,
    flush,
  } = useCanvasSaveQueue({
    programId,
    selectedId,
    selected,
    surfaceRef,
    onClearCheckpointRetry: clearCheckpointRetry,
  });

  const handleImageBlocked = useCallback(() => setImageBlocked(true), []);

  const effectiveLessonTitle = lesson?.title || lessonTitle;
  const lessonBlocks = useMemo(
    () => lesson?.blocks?.map((block, index) => ({
      id: `block-${index}`,
      title: block.title,
      body: block.body,
    })),
    [lesson?.blocks],
  );

  useEffect(() => {
    if (!enabled) return;
    if (!selectedId && canvases.length) setSelectedId(canvases[0].id);
  }, [enabled, canvases, selectedId]);

  const doCreate = async () => {
    setError(null);
    if (selectedId && !await flush()) return;
    const title = createTitle.trim();
    if (!title) { setError('Give this canvas a title before creating it.'); return; }
    const sceneJson = createEmptyCanvasSceneJson();
    const request = createRetry.current ?? {
      operationId: makeId(), canvasId: makeId(), programId, lessonId: lessonId ?? null,
      title, description: createDescription.trim(), sceneJson: JSON.parse(sceneJson) as JsonValue,
    };
    createRetry.current = request;
    try {
      const result = await create.mutateAsync(request);
      const created = result.canvases.find((canvas) => canvas.id === request.canvasId);
      if (!created) throw new Error('The new canvas was not returned by the workspace.');
      createRetry.current = null; setCreationOpen(false); setCreateTitle(''); setCreateDescription(''); setSelectedId(created.id);
    } catch (failure) { setError(failure instanceof Error ? failure.message : 'Canvas could not be created.'); }
  };

  const switchCanvas = async (id: string) => {
    if (id === selectedId) return;
    if (!await flush()) return;
    setSelectedId(id); setError(null); setImageBlocked(false); setExportError(null);
  };

  const reloadLatest = async () => {
    const result = await query.refetch();
    const latest = result.data?.canvases.find((canvas) => canvas.id === selectedId);
    if (!latest) return;
    applyLoadedCanvas(latest);
  };

  const makeCheckpoint = async () => {
    if (!selected || !draft || !await flush()) return;
    const name = checkpointName.trim();
    if (!name) { setError('Name this checkpoint first.'); return; }
    const request = checkpointRetry.current ?? {
      operationId: makeId(), snapshotId: makeId(), programId, canvasId: selected.id,
      expectedRevision: revisionRef.current, name,
    };
    checkpointRetry.current = request;
    try {
      await checkpoint.mutateAsync(request);
      checkpointRetry.current = null;
      setCheckpointName('');
      setError(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Checkpoint could not be created.');
    }
  };

  const restoreSnapshot = async () => {
    const snapshot = confirmRestore;
    const pendingRetry = restoreRetry.current;
    if (!selected || (!snapshot && !pendingRetry) || !(await flush())) return;
    const request = pendingRetry ?? {
      operationId: makeId(), preRestoreSnapshotId: makeId(), programId, canvasId: selected.id,
      snapshotId: snapshot!.id, expectedRevision: revisionRef.current,
    };
    restoreRetry.current = request;
    try {
      const result = await restore.mutateAsync(request);
      const latest = result.canvases.find((canvas) => canvas.id === selected.id);
      if (!latest) throw new Error('The restored canvas was not returned by the workspace.');
      restoreRetry.current = null;
      applyLoadedCanvas(latest);
      setConfirmRestore(null);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Checkpoint could not be restored.');
    }
  };

  const exportFile = async (kind: CanvasExportKind) => {
    setExportError(null);
    try {
      const blob = await surfaceRef.current?.exportScene(kind);
      if (!blob) throw new Error('The drawing surface is still opening. Try again shortly.');
      const { name, filters } = canvasFile(draft?.title ?? '', kind);
      const saved = await api.saveBinaryFile(name, filters, await base64Of(blob));
      if (!saved.ok) throw new Error(saved.error);
    } catch (failure) {
      setExportError(failure instanceof Error ? failure.message : 'This canvas could not be exported.');
    }
  };

  const outline = draft?.outline ?? [];
  const checkpointItems = selected?.snapshots ?? [];
  const emptyScene = (draft?.elementCount ?? 0) === 0;
  const creationError = create.isError ? create.error.message : null;

  if (query.isLoading) return <section className="rounded-xl border border-border-subtle bg-surface p-6"><p role="status" className="flex items-center gap-2 text-sm text-text-muted"><LoaderCircle size={16} className="animate-spin" /> Loading your canvases…</p></section>;
  if (query.isError) return <section className="rounded-xl border border-border-subtle bg-surface p-6"><h3 className="font-sans text-lg font-semibold tracking-tight text-text-primary">Canvas could not load</h3><p className="mt-2 text-sm text-text-secondary">{query.error.message}</p><button type="button" onClick={() => void query.refetch()} className="mt-4 inline-flex h-8 items-center rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover">Retry</button></section>;

  return <section aria-label="Learning canvas workspace" className="overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm">
    <header className="flex flex-wrap items-start justify-between gap-4 border-b border-border-subtle bg-surface px-5 py-4 sm:px-6"><div><div className="flex items-center gap-2 text-xxs font-semibold uppercase tracking-[.16em] text-accent"><Sparkles size={13} /> Studio Canvas</div><h2 className="mt-0.5 font-sans text-xl font-semibold tracking-tight text-text-primary">Learning canvas</h2><p className="mt-1 max-w-2xl text-xs leading-5 text-text-secondary">Sketch ideas alongside {lessonTitle}. Shapes, connectors, and text are saved privately with this program.</p></div><button type="button" onClick={() => { setCreationOpen((open) => !open); setError(null); }} className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover"><Plus size={14} /> Create canvas</button></header>
    {error && <div role="alert" className="mx-5 mt-4 flex items-center justify-between gap-3 rounded-xl border border-danger/30 bg-danger-muted p-3 text-sm text-danger-fg sm:mx-6"><span>{error}</span>{!conflict && <button type="button" onClick={() => { if (createRetry.current) void doCreate(); else if (checkpointRetry.current) void makeCheckpoint(); else if (restoreRetry.current) void restoreSnapshot(); else void flush(); }} className="inline-flex h-7 shrink-0 items-center rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-primary shadow-control hover:bg-surface-raised">Retry</button>}</div>}
    {creationOpen && <div className="grid gap-3 border-b border-border-subtle bg-surface-sunken/50 p-5 sm:grid-cols-[1fr_1fr_auto] sm:items-end"><label className="grid gap-1.5 text-xs font-medium text-text-secondary">Canvas title<input autoFocus aria-label="Canvas title" value={createTitle} onChange={(e) => { if (createRetry.current && e.target.value.trim() !== createRetry.current.title) createRetry.current = null; setCreateTitle(e.target.value); }} placeholder="e.g. A map of the argument" className="h-9 rounded-lg border border-border-default bg-surface px-3 text-sm text-text-primary shadow-control outline-hidden focus:border-accent" /></label><label className="grid gap-1.5 text-xs font-medium text-text-secondary">Describe your drawing or its meaning<textarea aria-label="Describe your drawing or its meaning" rows={2} value={createDescription} onChange={(e) => { if (createRetry.current && e.target.value.trim() !== createRetry.current.description) createRetry.current = null; setCreateDescription(e.target.value); }} placeholder="A written alternative that explains what this canvas shows" className="resize-y rounded-lg border border-border-default bg-surface px-3 py-2 text-sm text-text-primary shadow-control outline-hidden focus:border-accent" /></label><button type="button" disabled={create.isPending || !createTitle.trim()} onClick={() => void doCreate()} className="inline-flex h-9 items-center justify-center gap-1.5 rounded-lg bg-action px-4 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover disabled:opacity-45">{create.isPending ? <LoaderCircle size={14} className="animate-spin" /> : <Plus size={14} />} Create</button>{creationError && <p role="alert" className="text-xs text-danger-fg sm:col-span-3">{creationError} Use Retry to safely repeat this creation.</p>}</div>}

    {canvases.length === 0 ? <div className="grid min-h-64 place-items-center px-6 py-12 text-center"><div className="max-w-md"><div className="mx-auto grid h-11 w-11 place-items-center rounded-xl bg-accent-muted text-accent"><PenToolIcon /></div><h3 className="mt-4 font-sans text-lg font-semibold tracking-tight text-text-primary">A visual page for your thinking</h3><p className="mt-1.5 text-sm leading-6 text-text-secondary">Start a canvas to connect ideas, sketch a process, or make a written visual note for this lesson.</p><button type="button" onClick={() => setCreationOpen(true)} className="mt-4 inline-flex h-8 items-center rounded-lg bg-action px-4 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover">Create your first canvas</button></div></div> : <>
      <div className="flex gap-1.5 overflow-x-auto border-b border-border-subtle px-4 py-2.5" aria-label="Canvases">{canvases.map((canvas) => <button type="button" key={canvas.id} aria-pressed={canvas.id === selectedId} onClick={() => void switchCanvas(canvas.id)} className={`inline-flex h-7 max-w-[230px] shrink-0 items-center truncate rounded-lg border px-3 text-xs transition-colors ${canvas.id === selectedId ? 'border-accent/50 bg-accent-muted/45 font-medium text-accent' : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary'}`}>Canvas: {canvas.title}</button>)}</div>
      {selected && draft && <div className="p-4 sm:p-5">
        <div className="mb-4 grid gap-3 sm:grid-cols-[minmax(180px,.75fr)_minmax(240px,1.5fr)_auto] sm:items-start"><label className="grid gap-1 text-xxs font-semibold uppercase tracking-[.12em] text-text-muted">Title<input aria-label="Canvas title" value={draft.title} onChange={(e) => saveDraft({ title: e.target.value })} className="h-9 rounded-lg border border-border-default bg-surface px-3 text-sm font-medium normal-case tracking-normal text-text-primary shadow-control outline-hidden focus:border-accent" /></label><label className="grid gap-1 text-xxs font-semibold uppercase tracking-[.12em] text-text-muted">Written description<textarea aria-label="Describe your drawing or its meaning" rows={2} value={draft.description} onChange={(e) => saveDraft({ description: e.target.value })} placeholder="Explain this drawing in words for someone who cannot see it" className="resize-y rounded-lg border border-border-default bg-surface px-3 py-2 text-sm font-normal normal-case leading-5 tracking-normal text-text-primary shadow-control outline-hidden focus:border-accent" /></label><div className="flex items-center gap-2 pt-1 text-xs text-text-muted" aria-live="polite">{saveState === 'dirty' ? <><Clock3 size={14} /> Unsaved changes</> : saveState === 'saving' ? <><LoaderCircle size={14} className="animate-spin" /> Saving</> : saveState === 'error' ? <><AlertCircle size={14} className="text-danger-fg" /> Not saved</> : <><Check size={14} className="text-success-fg" /> Saved</>}</div></div>
        <div className="mb-4">
          <DiagramTemplatesToolbar
            lessonTitle={effectiveLessonTitle}
            lessonObjective={lesson?.objective}
            lessonBlocks={lessonBlocks}
            theme={theme}
            onApplyTemplate={(sceneJson, nextOutline, elementCount) => {
              handleSceneChange({ sceneJson, outline: nextOutline, elementCount });
              bumpSurfaceVersion();
            }}
          />
        </div>
        {sceneError && <div role="alert" className="mb-3 rounded-lg border border-warning/30 bg-warning-muted/40 p-3 text-xs text-warning-fg">{sceneError} Saving is paused until the scene is simplified or corrected.</div>}
        {imageBlocked && <p role="status" className="mb-3 rounded-lg bg-accent-muted/50 px-3 py-2 text-xs text-text-secondary">Image attachments aren’t available on Canvas yet. You can still draw shapes, lines, and text.</p>}
        {conflict && <div role="alert" className="mb-3 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-warning/30 bg-warning-muted/40 p-3 text-xs text-text-secondary"><span>This canvas changed elsewhere. Reload the latest version to continue; unsaved local edits will be replaced.</span><button type="button" onClick={() => void reloadLatest()} className="inline-flex h-8 items-center rounded-lg border border-border-default bg-surface px-3 font-medium text-text-primary shadow-control hover:bg-surface-raised">Reload latest</button></div>}
        <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_270px]"><div className="relative z-10 min-w-0"><Suspense fallback={<div role="status" className="grid min-h-[460px] place-items-center rounded-xl border border-border-subtle bg-bg text-sm text-text-muted">Opening drawing tools…</div>}><LazyCanvasSurface key={`${selected.id}:${surfaceVersion}`} ref={surfaceRef} sceneJson={draft.sceneJson} theme={theme} onSceneChange={handleSceneChange} onImageBlocked={handleImageBlocked} onSceneError={reportSceneError} /></Suspense>
          <div className="relative z-20 mt-3 flex flex-wrap items-center gap-2"><span className="mr-1 text-xxs text-text-muted">Export a copy</span><button type="button" disabled={emptyScene} onClick={() => void exportFile('json')} className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-2.5 text-xxs font-medium text-text-secondary shadow-control transition-colors hover:border-border-strong hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"><FileJson2 size={12} /> .excalidraw</button><button type="button" disabled={emptyScene} onClick={() => void exportFile('svg')} className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-2.5 text-xxs font-medium text-text-secondary shadow-control transition-colors hover:border-border-strong hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"><ArrowDownToLine size={12} /> SVG</button><button type="button" disabled={emptyScene} onClick={() => void exportFile('png')} className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-border-default bg-surface px-2.5 text-xxs font-medium text-text-secondary shadow-control transition-colors hover:border-border-strong hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"><ImageDown size={12} /> PNG</button><span className="basis-full text-left text-xxs text-text-muted sm:ml-auto sm:basis-auto sm:text-right">{emptyScene ? 'Add an element to enable export' : `${draft.elementCount} ${draft.elementCount === 1 ? 'element' : 'elements'}`}</span></div>{exportError && <p role="alert" className="mt-2 text-xs text-danger-fg">{exportError}</p>}</div>
          <CanvasSidebar
            outline={outline}
            outlineOpen={outlineOpen}
            onToggleOutline={() => setOutlineOpen((open) => !open)}
            checkpointName={checkpointName}
            onCheckpointNameChange={(value) => {
              if (checkpointRetry.current && value.trim() !== checkpointRetry.current.name) checkpointRetry.current = null;
              setCheckpointName(value);
            }}
            checkpointPending={checkpoint.isPending}
            saveState={saveState}
            checkpoints={checkpointItems}
            onCreateCheckpoint={() => void makeCheckpoint()}
            onRequestRestore={(item) => { restoreRetry.current = null; setConfirmRestore(item); }}
          />
        </div>
        <div className="mt-4 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-t border-border-subtle pt-3 text-xxs text-text-muted"><span>Updated {formatCanvasTimestamp(selected.updatedAt)} · Revision {revision}</span><span className="text-left sm:text-right">Private to this learning program</span></div>
      </div>}
    </>}
    <CanvasRestoreDialog
      snapshot={confirmRestore}
      pending={restore.isPending}
      onCancel={() => { restoreRetry.current = null; setConfirmRestore(null); }}
      onConfirm={() => void restoreSnapshot()}
    />
  </section>;
}

function PenToolIcon() {
  return <span aria-hidden="true" className="font-serif text-2xl leading-none">✎</span>;
}
