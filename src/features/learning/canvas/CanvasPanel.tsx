import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';

import {
  AlertCircle,
  ArrowDownToLine,
  Check,
  ChevronDown,
  Clock3,
  Download,
  FileJson2,
  FileText,
  ImageDown,
  LayoutTemplate,
  LoaderCircle,
  PenLine,
  Plus,
} from 'lucide-react';

import { Button } from '@/components/ui/primitives/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/primitives/popover';
import { CanvasRestoreDialog } from '@/features/learning/canvas/CanvasRestoreDialog';
import { createEmptyCanvasScene } from '@/features/learning/canvas/canvasScene';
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
import { cn } from '@/lib/dom/utils';

import type { Theme } from '@excalidraw/excalidraw/element/types';

const LazyCanvasSurface = lazy(() => import('@/features/learning/canvas/CanvasSurface'));

function makeId() {
  return crypto.randomUUID();
}

function CanvasLoadingSkeleton() {
  return (
    <div
      role="status"
      aria-label="Opening drawing tools…"
      className="flex h-[calc(100dvh-11rem)] min-h-[540px] flex-col rounded-xl border border-border-subtle bg-surface p-4"
    >
      <div className="mx-auto flex h-9 w-72 items-center justify-center gap-2 rounded-lg border border-border-subtle bg-surface-raised px-3">
        <span className="h-4 w-4 rounded bg-surface-sunken" />
        <span className="h-4 w-4 rounded bg-surface-sunken" />
        <span className="h-4 w-4 rounded bg-surface-sunken" />
        <span className="h-4 w-4 rounded bg-surface-sunken" />
      </div>
      <div className="mt-4 grid flex-1 place-items-center rounded-lg border border-dashed border-border-subtle bg-surface-sunken/35">
        <span className="text-xs text-text-muted">Opening drawing tools…</span>
      </div>
    </div>
  );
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
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [templatesOpen, setTemplatesOpen] = useState(false);
  const [descriptionOpen, setDescriptionOpen] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);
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
    const sceneJson = createEmptyCanvasScene();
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
    if (id === selectedId) { setSwitcherOpen(false); return; }
    if (!await flush()) return;
    setSelectedId(id); setSwitcherOpen(false); setError(null); setImageBlocked(false); setExportError(null);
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

  const exportFile = async (kind: 'json' | 'svg' | 'png') => {
    setExportError(null);
    try {
      const blob = await surfaceRef.current?.exportScene(kind);
      if (!blob) throw new Error('The drawing surface is still opening. Try again shortly.');
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = `${(draft?.title || 'learning-canvas').replace(/[^a-z0-9-_]+/gi, '-').toLowerCase()}.${kind === 'json' ? 'excalidraw' : kind}`;
      anchor.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      setExportOpen(false);
    } catch (failure) {
      setExportError(failure instanceof Error ? failure.message : 'This canvas could not be exported.');
    }
  };

  const outline = draft?.outline ?? [];
  const checkpointItems = selected?.snapshots ?? [];
  const emptyScene = (draft?.elementCount ?? 0) === 0;
  const creationError = create.isError ? create.error.message : null;

  if (query.isLoading) return <section className="rounded-xl border border-border-subtle bg-surface p-6"><p role="status" className="flex items-center gap-2 text-sm text-text-muted"><LoaderCircle size={16} className="animate-spin" /> Loading your canvases…</p></section>;
  if (query.isError) return <section className="rounded-xl border border-border-subtle bg-surface p-6"><h3 className="font-sans text-lg font-semibold tracking-tight text-text-primary">Canvas could not load</h3><p className="mt-2 text-sm text-text-secondary">{query.error.message}</p><Button type="button" size="sm" onClick={() => void query.refetch()} className="mt-4">Retry</Button></section>;

  const saveLabel = saveState === 'dirty'
    ? 'Unsaved changes'
    : saveState === 'saving'
      ? 'Saving'
      : saveState === 'error'
        ? 'Not saved'
        : 'Saved';
  const saveDotClass = saveState === 'dirty'
    ? 'bg-warning'
    : saveState === 'saving'
      ? 'bg-accent animate-pulse'
      : saveState === 'error'
        ? 'bg-danger'
        : 'bg-success';

  return <section aria-label="Learning canvas workspace" className="overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm">
    {/* Single slim 40px top bar: switcher, inline title edit, save-state dot, templates popover, description toggle, export menu, new canvas */}
    <header className="flex min-h-10 flex-wrap items-center gap-1.5 border-b border-border-subtle bg-surface px-3 py-1">
      {canvases.length > 0 ? (
        <Popover open={switcherOpen} onOpenChange={setSwitcherOpen}>
          <PopoverTrigger asChild>
            <button
              type="button"
              aria-label="Switch canvas"
              className="inline-flex h-7 shrink-0 items-center gap-1 rounded-md px-2 text-xs font-medium text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            >
              <PenLine size={13} className="text-accent" aria-hidden="true" />
              <span className="hidden sm:inline">{canvases.length} {canvases.length === 1 ? 'canvas' : 'canvases'}</span>
              <ChevronDown size={12} aria-hidden="true" />
            </button>
          </PopoverTrigger>
          <PopoverContent align="start" className="w-64 p-1.5">
            <div className="max-h-60 space-y-0.5 overflow-y-auto" aria-label="Canvases">
              {canvases.map((canvas) => (
                <button
                  key={canvas.id}
                  type="button"
                  aria-pressed={canvas.id === selectedId}
                  onClick={() => void switchCanvas(canvas.id)}
                  className={cn(
                    'flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors',
                    canvas.id === selectedId
                      ? 'bg-accent-muted font-medium text-accent'
                      : 'text-text-secondary hover:bg-surface-raised hover:text-text-primary',
                  )}
                >
                  <span className="truncate">Canvas: {canvas.title}</span>
                  {canvas.id === selectedId && <Check size={12} className="shrink-0" aria-hidden="true" />}
                </button>
              ))}
            </div>
            <div className="mt-1 border-t border-border-subtle pt-1">
              <button
                type="button"
                onClick={() => { setSwitcherOpen(false); setCreationOpen(true); setError(null); }}
                className="flex w-full items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary"
              >
                <Plus size={12} aria-hidden="true" />
                <span>New canvas</span>
              </button>
            </div>
          </PopoverContent>
        </Popover>
      ) : (
        <span className="inline-flex h-7 items-center gap-1.5 px-1 text-xs font-medium text-text-primary">
          <PenLine size={13} className="text-accent" aria-hidden="true" />
          <span>Canvas</span>
        </span>
      )}

      {selected && draft && (
        <>
          <span aria-hidden="true" className="h-4 w-px bg-border-subtle" />
          <input
            aria-label="Canvas title"
            value={draft.title}
            onChange={(e) => saveDraft({ title: e.target.value })}
            placeholder="Untitled canvas"
            className="h-7 min-w-[8rem] max-w-[16rem] flex-1 rounded-md border border-transparent bg-transparent px-2 text-xs font-semibold text-text-primary outline-hidden transition-colors hover:border-border-subtle focus:border-accent focus:bg-surface"
          />
          <span
            aria-live="polite"
            title={saveLabel}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-full px-2 py-0.5 text-xxs text-text-muted"
          >
            <span aria-hidden="true" className={cn('h-1.5 w-1.5 rounded-full', saveDotClass)} />
            <span>{saveLabel}</span>
          </span>
        </>
      )}

      <div className="ml-auto flex shrink-0 items-center gap-1">
        {selected && draft && (
          <>
            <Popover open={templatesOpen} onOpenChange={setTemplatesOpen}>
              <PopoverTrigger asChild>
                <Button type="button" variant="ghost" size="sm" className="h-7 gap-1 px-2 text-xs">
                  <LayoutTemplate size={13} aria-hidden="true" />
                  <span className="hidden md:inline">Templates</span>
                </Button>
              </PopoverTrigger>
              <PopoverContent align="end" className="w-[min(42rem,calc(100vw-2rem))] p-3">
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
              </PopoverContent>
            </Popover>

            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-expanded={descriptionOpen}
              onClick={() => setDescriptionOpen((open) => !open)}
              className={cn('h-7 gap-1 px-2 text-xs', descriptionOpen && 'bg-accent-muted text-accent')}
            >
              <FileText size={13} aria-hidden="true" />
              <span className="hidden md:inline">Description</span>
            </Button>

            <Popover open={exportOpen} onOpenChange={setExportOpen}>
              <PopoverTrigger asChild>
                <Button type="button" variant="ghost" size="sm" className="h-7 gap-1 px-2 text-xs" aria-label="Export canvas">
                  <Download size={13} aria-hidden="true" />
                  <span className="hidden sm:inline">Export</span>
                </Button>
              </PopoverTrigger>
              <PopoverContent align="end" className="w-52 p-1.5">
                <div className="px-2 py-1 text-xxs text-text-muted">
                  {emptyScene ? 'Add an element to enable export' : `${draft.elementCount} ${draft.elementCount === 1 ? 'element' : 'elements'}`}
                </div>
                <div className="mt-1 space-y-0.5">
                  <button
                    type="button"
                    disabled={emptyScene}
                    onClick={() => void exportFile('json')}
                    className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-xs text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"
                  >
                    <FileJson2 size={13} aria-hidden="true" /> .excalidraw
                  </button>
                  <button
                    type="button"
                    disabled={emptyScene}
                    onClick={() => void exportFile('svg')}
                    className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-xs text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"
                  >
                    <ArrowDownToLine size={13} aria-hidden="true" /> SVG
                  </button>
                  <button
                    type="button"
                    disabled={emptyScene}
                    onClick={() => void exportFile('png')}
                    className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-xs text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary disabled:opacity-40"
                  >
                    <ImageDown size={13} aria-hidden="true" /> PNG
                  </button>
                </div>
              </PopoverContent>
            </Popover>
          </>
        )}

        <Button
          type="button"
          size="sm"
          onClick={() => { setCreationOpen((open) => !open); setError(null); }}
          className="h-7 gap-1 px-2.5 text-xs"
        >
          <Plus size={13} aria-hidden="true" /> Create canvas
        </Button>
      </div>
    </header>

    {error && <div role="alert" className="mx-3 mt-2.5 flex items-center justify-between gap-3 rounded-lg border border-danger/30 bg-danger-muted px-3 py-2 text-xs text-danger-fg"><span>{error}</span>{!conflict && <Button type="button" variant="outline" size="sm" onClick={() => { if (createRetry.current) void doCreate(); else if (checkpointRetry.current) void makeCheckpoint(); else if (restoreRetry.current) void restoreSnapshot(); else void flush(); }} className="h-7 shrink-0 text-xs">Retry</Button>}</div>}

    {creationOpen && (
      <div className="grid gap-3 border-b border-border-subtle bg-surface-sunken/50 p-4 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
        <label className="grid gap-1 text-xs font-medium text-text-secondary">
          Canvas title
          <input
            autoFocus
            aria-label="New canvas title"
            value={createTitle}
            onChange={(e) => { if (createRetry.current && e.target.value.trim() !== createRetry.current.title) createRetry.current = null; setCreateTitle(e.target.value); }}
            placeholder="e.g. A map of the argument"
            className="h-8 rounded-lg border border-border-default bg-surface px-3 text-xs text-text-primary shadow-control outline-hidden focus:border-accent"
          />
        </label>
        <label className="grid gap-1 text-xs font-medium text-text-secondary">
          Describe your drawing or its meaning
          <textarea
            aria-label="New canvas description"
            rows={1}
            value={createDescription}
            onChange={(e) => { if (createRetry.current && e.target.value.trim() !== createRetry.current.description) createRetry.current = null; setCreateDescription(e.target.value); }}
            placeholder="A written alternative that explains what this canvas shows"
            className="resize-y rounded-lg border border-border-default bg-surface px-3 py-1.5 text-xs text-text-primary shadow-control outline-hidden focus:border-accent"
          />
        </label>
        <Button type="button" size="sm" disabled={create.isPending || !createTitle.trim()} onClick={() => void doCreate()} className="h-8 gap-1.5">
          {create.isPending ? <LoaderCircle size={13} className="animate-spin" /> : <Plus size={13} />} Create
        </Button>
        {creationError && <p role="alert" className="text-xs text-danger-fg sm:col-span-3">{creationError} Use Retry to safely repeat this creation.</p>}
      </div>
    )}

    {canvases.length === 0 ? (
      <div className="grid min-h-64 place-items-center px-6 py-12 text-center">
        <div className="max-w-md">
          <div className="mx-auto grid h-11 w-11 place-items-center rounded-xl bg-accent-muted text-accent">
            <PenLine size={20} aria-hidden="true" />
          </div>
          <h3 className="mt-4 font-sans text-lg font-semibold tracking-tight text-text-primary">A visual page for your thinking</h3>
          <p className="mt-1.5 text-sm leading-6 text-text-secondary">Start a canvas to connect ideas, sketch a process, or make a written visual note for {lessonTitle}.</p>
          <Button type="button" size="sm" onClick={() => setCreationOpen(true)} className="mt-4">Create your first canvas</Button>
        </div>
      </div>
    ) : (
      selected && draft && (
        <div className="p-2.5 sm:p-3">
          {descriptionOpen && (
            <div className="mb-2.5 rounded-lg border border-border-subtle bg-surface-sunken/40 p-2.5">
              <label className="grid gap-1 text-xxs font-semibold uppercase tracking-[.12em] text-text-muted">
                Written description
                <textarea
                  aria-label="Describe your drawing or its meaning"
                  rows={2}
                  value={draft.description}
                  onChange={(e) => saveDraft({ description: e.target.value })}
                  placeholder="Explain this drawing in words for someone who cannot see it"
                  className="resize-y rounded-lg border border-border-default bg-surface px-2.5 py-1.5 text-xs font-normal normal-case leading-5 tracking-normal text-text-primary shadow-control outline-hidden focus:border-accent"
                />
              </label>
            </div>
          )}

          {sceneError && <div role="alert" className="mb-2.5 rounded-lg border border-warning/30 bg-warning-muted/40 p-2.5 text-xs text-warning-fg">{sceneError} Saving is paused until the scene is simplified or corrected.</div>}
          {imageBlocked && <p role="status" className="mb-2.5 rounded-lg bg-accent-muted/50 px-3 py-1.5 text-xs text-text-secondary">Image attachments aren’t available on Canvas yet. You can still draw shapes, lines, and text.</p>}
          {conflict && <div role="alert" className="mb-2.5 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-warning/30 bg-warning-muted/40 p-2.5 text-xs text-text-secondary"><span>This canvas changed elsewhere. Reload the latest version to continue; unsaved local edits will be replaced.</span><Button type="button" variant="outline" size="sm" onClick={() => void reloadLatest()}>Reload latest</Button></div>}
          {exportError && <p role="alert" className="mb-2.5 rounded-lg border border-danger/30 bg-danger-muted px-3 py-2 text-xs text-danger-fg">{exportError}</p>}

          <div className="grid gap-3 xl:grid-cols-[minmax(0,1fr)_256px]">
            <div className="relative z-10 min-w-0">
              <Suspense fallback={<CanvasLoadingSkeleton />}>
                <LazyCanvasSurface
                  key={`${selected.id}:${surfaceVersion}`}
                  ref={surfaceRef}
                  sceneJson={draft.sceneJson}
                  theme={theme}
                  onSceneChange={handleSceneChange}
                  onImageBlocked={handleImageBlocked}
                  onSceneError={reportSceneError}
                />
              </Suspense>
            </div>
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
          <div className="mt-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-1 text-xxs text-text-muted">
            <span className="inline-flex items-center gap-1.5">
              {saveState === 'dirty' ? <Clock3 size={11} aria-hidden="true" /> : saveState === 'error' ? <AlertCircle size={11} className="text-danger-fg" aria-hidden="true" /> : null}
              Updated {formatCanvasTimestamp(selected.updatedAt)} · Revision {revision}
            </span>
            <span>Private to this learning program</span>
          </div>
        </div>
      )
    )}
    <CanvasRestoreDialog
      snapshot={confirmRestore}
      pending={restore.isPending}
      onCancel={() => { restoreRetry.current = null; setConfirmRestore(null); }}
      onConfirm={() => void restoreSnapshot()}
    />
  </section>;
}
