import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type RefObject } from 'react';

import { canvasTextOutline, parseCanvasScene } from '@/features/learning/canvas/canvasScene';
import type { CanvasSurfaceHandle } from '@/features/learning/canvas/CanvasSurface';
import { useSaveLearningCanvas } from '@/features/learning/canvas/useLearningCanvas';
import type { JsonValue, LearningCanvasDto, SaveLearningCanvasRequestDto } from '@/lib/bindings';
import { isConflict } from '@/lib/contracts/apiResult';
import { registerPendingSave } from '@/lib/lifecycle/pendingSaves';

export type SceneUpdate = { sceneJson: string; outline: string[]; elementCount: number };
export type CanvasEditable = { title: string; description: string; sceneJson: string; outline: string[]; elementCount: number };
export type CanvasSaveState = 'saved' | 'dirty' | 'saving' | 'error';

type StableSave = { request: SaveLearningCanvasRequestDto; payload: CanvasEditable };

function sceneString(value: JsonValue): string {
  return JSON.stringify(value);
}

function makeId(): string {
  return crypto.randomUUID();
}

export function initialCanvasEditable(canvas: LearningCanvasDto): CanvasEditable {
  const sceneJson = sceneString(canvas.sceneJson);
  try {
    const scene = parseCanvasScene(sceneJson);
    return {
      title: canvas.title,
      description: canvas.description,
      sceneJson,
      outline: canvasTextOutline(scene.elements),
      elementCount: canvas.elementCount,
    };
  } catch {
    return {
      title: canvas.title,
      description: canvas.description,
      sceneJson,
      outline: [],
      elementCount: canvas.elementCount,
    };
  }
}

function samePayload(a: CanvasEditable | null, b: CanvasEditable): boolean {
  return Boolean(
    a?.title.trim() === b.title.trim() &&
      a.description.trim() === b.description.trim() &&
      a.sceneJson === b.sceneJson,
  );
}

/**
 * Serialized autosave & revision queue for the selected canvas. Registers with
 * the global pending-save registry so navigation waits for in-flight writes.
 */
export function useCanvasSaveQueue({
  programId,
  selectedId,
  selected,
  surfaceRef,
  onClearCheckpointRetry,
}: {
  programId: string;
  selectedId: string | null;
  selected: LearningCanvasDto | null;
  surfaceRef: RefObject<CanvasSurfaceHandle | null>;
  onClearCheckpointRetry: () => void;
}) {
  const save = useSaveLearningCanvas();
  const [draft, setDraftState] = useState<CanvasEditable | null>(null);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [conflict, setConflict] = useState(false);
  const [sceneError, setSceneError] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<CanvasSaveState>('saved');
  const [surfaceVersion, setSurfaceVersion] = useState(0);

  const draftRef = useRef<CanvasEditable | null>(null);
  const savedRef = useRef<CanvasEditable | null>(null);
  const revisionRef = useRef<number>(0);
  const selectedRef = useRef<string | null>(selectedId);
  const drainRef = useRef<() => Promise<boolean>>(async () => true);
  const inFlight = useRef<Promise<boolean> | null>(null);
  const autosaveTimer = useRef<number | null>(null);
  const retrySave = useRef<StableSave | null>(null);
  const sceneErrorRef = useRef<string | null>(null);
  const conflictRef = useRef(false);
  const clearCheckpointRetryRef = useRef(onClearCheckpointRetry);

  const setDraft = useCallback((value: CanvasEditable | null) => {
    draftRef.current = value;
    setDraftState(value);
  }, []);

  const updateRevision = useCallback((next: number) => {
    revisionRef.current = next;
    setRevision(next);
  }, []);

  const applyLoadedCanvas = useCallback(
    (canvas: LearningCanvasDto) => {
      const value = initialCanvasEditable(canvas);
      setDraft(value);
      savedRef.current = value;
      updateRevision(canvas.revision);
      retrySave.current = null;
      conflictRef.current = false;
      setConflict(false);
      sceneErrorRef.current = null;
      setSceneError(null);
      setError(null);
      setSaveState('saved');
      setSurfaceVersion((version) => version + 1);
    },
    [setDraft, updateRevision],
  );

  const saveDraft = useCallback((next: Partial<CanvasEditable>) => {
    const current = draftRef.current;
    if (!current) return;
    const changed = Object.entries(next).some(([key, value]) => {
      const previous = current[key as keyof CanvasEditable];
      return Array.isArray(value) && Array.isArray(previous)
        ? value.length !== previous.length || value.some((item, index) => item !== previous[index])
        : value !== previous;
    });
    if (!changed) return;
    const value = { ...current, ...next };
    draftRef.current = value;
    setDraftState(value);
    clearCheckpointRetryRef.current();
    if (!conflictRef.current && !sceneErrorRef.current) {
      setSaveState(
        !inFlight.current && !retrySave.current && samePayload(savedRef.current, value)
          ? 'saved'
          : 'dirty',
      );
    }
    setError(null);
  }, []);

  const reportSceneError = useCallback((message: string) => {
    sceneErrorRef.current = message;
    setSceneError(message);
    setSaveState('error');
  }, []);

  const clearSceneError = useCallback(() => {
    sceneErrorRef.current = null;
    setSceneError(null);
  }, []);

  const handleSceneChange = useCallback(
    (scene: SceneUpdate) => {
      clearSceneError();
      saveDraft(scene);
    },
    [clearSceneError, saveDraft],
  );

  const clearAutosave = useCallback(() => {
    if (autosaveTimer.current !== null) window.clearTimeout(autosaveTimer.current);
    autosaveTimer.current = null;
  }, []);

  const flushSurface = useCallback(() => {
    surfaceRef.current?.flush?.();
  }, [surfaceRef]);

  const drain = useCallback((): Promise<boolean> => {
    // A navigation flush owns the pending edit. Its old debounce must not retry
    // a failed write behind the error message after the flush has returned.
    clearAutosave();
    flushSurface();
    if (inFlight.current) return inFlight.current;
    const work = (async () => {
      while (true) {
        const current = draftRef.current;
        const canvasId = selectedRef.current;
        if (!current || !canvasId) return true;
        if (conflictRef.current) {
          setSaveState('error');
          return false;
        }
        if (sceneErrorRef.current) {
          setSaveState('error');
          return false;
        }
        if (!retrySave.current && samePayload(savedRef.current, current)) {
          setSaveState('saved');
          return true;
        }

        let operation = retrySave.current;
        if (!operation) {
          let parsedScene: JsonValue;
          try {
            parsedScene = JSON.parse(current.sceneJson) as JsonValue;
          } catch (failure) {
            setSaveState('error');
            setError(
              failure instanceof Error
                ? failure.message
                : 'Canvas scene is malformed and could not be saved.',
            );
            return false;
          }
          const request: SaveLearningCanvasRequestDto = {
            operationId: makeId(),
            programId,
            canvasId,
            expectedRevision: revisionRef.current,
            title: current.title.trim(),
            description: current.description.trim(),
            sceneJson: parsedScene,
          };
          if (!request.title) {
            setError('Add a title before saving this canvas.');
            setSaveState('error');
            return false;
          }
          operation = {
            request,
            payload: { ...current, title: request.title, description: request.description },
          };
          retrySave.current = operation;
        }
        setSaveState('saving');
        setError(null);
        try {
          const result = await save.mutateAsync(operation.request);
          const latest = result.canvases.find((canvas) => canvas.id === canvasId);
          if (!latest) throw new Error('The saved canvas was not returned by the workspace.');
          if (latest.revision !== operation.request.expectedRevision + 1) {
            retrySave.current = null;
            conflictRef.current = true;
            setConflict(true);
            setSaveState('error');
            setError(
              'This canvas advanced to a newer version while this save was being confirmed. Reload the latest version before continuing.',
            );
            return false;
          }
          updateRevision(latest.revision);
          savedRef.current = operation.payload;
          retrySave.current = null;
          if (sceneErrorRef.current) {
            setSaveState('error');
            return false;
          }
          // Edits made during the write remain in draftRef and are drained as a
          // second serialized save using the revision returned above.
          if (!samePayload(savedRef.current, draftRef.current ?? operation.payload)) continue;
          setSaveState('saved');
          return true;
        } catch (failure) {
          setSaveState('error');
          setError(failure instanceof Error ? failure.message : 'Canvas could not be saved.');
          if (isConflict(failure)) {
            conflictRef.current = true;
            setConflict(true);
          }
          return false;
        }
      }
    })();
    inFlight.current = work;
    return work.finally(() => {
      if (inFlight.current === work) inFlight.current = null;
    });
  }, [clearAutosave, flushSurface, programId, save, updateRevision]);

  useLayoutEffect(() => {
    selectedRef.current = selectedId;
    drainRef.current = drain;
    clearCheckpointRetryRef.current = onClearCheckpointRetry;
  }, [drain, onClearCheckpointRetry, selectedId]);

  useLayoutEffect(() => flushSurface, [flushSurface]);

  useEffect(() => {
    const unregister = registerPendingSave(() => drainRef.current());
    return () => {
      void drainRef.current().finally(unregister);
    };
  }, []);

  // Selection is the only synchronization boundary: cache updates during autosave
  // must not overwrite edits typed while a previous revision was being written.
  const resetDraft = useEffectEvent(() => {
    if (!selected) return;
    applyLoadedCanvas(selected);
  });
  useEffect(() => {
    resetDraft();
  }, [selectedId]);

  useEffect(() => {
    if (
      !selected ||
      !draft ||
      samePayload(savedRef.current, draft) ||
      sceneError ||
      saveState !== 'dirty' ||
      inFlight.current
    ) {
      return;
    }
    autosaveTimer.current = window.setTimeout(() => {
      void drainRef.current();
    }, 650);
    return clearAutosave;
  }, [clearAutosave, draft, saveState, sceneError, selected, selectedId]);

  const flush = useCallback(async () => {
    if (inFlight.current) {
      const first = await inFlight.current;
      if (!first) return false;
    }
    return drainRef.current();
  }, []);

  const bumpSurfaceVersion = useCallback(() => {
    setSurfaceVersion((version) => version + 1);
  }, []);

  return {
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
  };
}
