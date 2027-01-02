import type { ExcalidrawElement } from '@excalidraw/excalidraw/element/types';
import type { AppState, BinaryFiles } from '@excalidraw/excalidraw/types';

export type CanvasScene = {
  type: 'excalidraw';
  version: number;
  source: string;
  elements: ExcalidrawElement[];
  appState: Record<string, unknown>;
  files: Record<string, never>;
};

export type ExcalidrawSerializeAsJson = (
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
  type: 'local' | 'database',
) => string;

const PERSISTED_APP_STATE = ['viewBackgroundColor', 'theme', 'gridSize'] as const;
const SCENE_SOURCE = 'Sourcework Learning Studio';
const EMPTY_SCENE_VERSION = 2;

function validateCanvasElements(elements: readonly ExcalidrawElement[], files: BinaryFiles): void {
  if (Object.keys(files).length > 0 || elements.some((element) => element.type === 'image')) {
    throw new Error('Images cannot be added to this canvas yet. You can still draw shapes, lines, and text.');
  }
  if (elements.some((element) => element.type === 'embeddable' || element.type === 'iframe')) {
    throw new Error('External embeds aren’t available on Canvas. You can still draw shapes, lines, and text.');
  }
}

function stableAppState(appState: Partial<AppState>): Record<string, unknown> {
  return Object.fromEntries(
    PERSISTED_APP_STATE.flatMap((key) => (appState[key] === undefined ? [] : [[key, appState[key]]])),
  );
}

/**
 * Pure empty scene literal so creating a blank canvas never eagerly loads
 * Excalidraw before the drawing surface opens.
 */
export function createEmptyCanvasScene(appState: Partial<AppState> = {}): CanvasScene {
  return {
    type: 'excalidraw',
    version: EMPTY_SCENE_VERSION,
    source: SCENE_SOURCE,
    elements: [],
    appState: stableAppState(appState),
    files: {},
  };
}

export function createEmptyCanvasSceneJson(appState: Partial<AppState> = {}): string {
  return JSON.stringify(createEmptyCanvasScene(appState));
}

/**
 * Keep Excalidraw's supported element serialization while dropping view and
 * selection state, using a caller-supplied `serializeAsJSON` so callers that
 * already loaded Excalidraw can flush synchronously without a top-level import.
 */
export function serializeCanvasSceneWith(
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
  serializeAsJson: ExcalidrawSerializeAsJson,
): string {
  validateCanvasElements(elements, files);
  const official = JSON.parse(serializeAsJson(elements, appState, {}, 'database')) as CanvasScene;
  const scene: CanvasScene = {
    type: 'excalidraw',
    version: official.version,
    source: SCENE_SOURCE,
    elements: official.elements.filter((element) => !element.isDeleted),
    appState: stableAppState(appState),
    files: {},
  };
  return JSON.stringify(scene);
}

/**
 * Keep Excalidraw's supported element serialization while dropping view and
 * selection state. Dynamically imports Excalidraw only for non-empty scenes so
 * this module stays out of the eager Canvas tab bundle.
 */
export async function serializeCanvasScene(
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
): Promise<string> {
  validateCanvasElements(elements, files);
  if (elements.length === 0) {
    return createEmptyCanvasSceneJson(appState);
  }
  const { serializeAsJSON } = await import('@excalidraw/excalidraw');
  return serializeCanvasSceneWith(elements, appState, files, serializeAsJSON);
}

export function parseCanvasScene(sceneJson: string): CanvasScene {
  const value: unknown = JSON.parse(sceneJson);
  if (!value || typeof value !== 'object' || !('elements' in value) || !Array.isArray(value.elements)) {
    throw new Error('This canvas could not be opened because its drawing data is invalid.');
  }
  const candidate = value as { type?: unknown; elements: unknown[]; version?: unknown; source?: unknown; appState?: unknown; files?: unknown };
  const isRecord = (item: unknown): item is Record<string, unknown> => Boolean(item) && typeof item === 'object' && !Array.isArray(item);
  if (candidate.type !== 'excalidraw' || !Number.isInteger(candidate.version) || Number(candidate.version) < 1
    || !isRecord(candidate.appState) || !isRecord(candidate.files) || Object.keys(candidate.files).length > 0) {
    throw new Error('This canvas could not be opened because its drawing data is invalid.');
  }
  if (candidate.elements.some((element) => !isRecord(element) || typeof element.id !== 'string' || !element.id.trim()
    || typeof element.type !== 'string' || !element.type.trim() || element.type === 'image')) {
    throw new Error('This canvas contains an unsupported element.');
  }
  if (candidate.elements.some((element) => (element as { type: string }).type === 'embeddable' || (element as { type: string }).type === 'iframe')) {
    throw new Error('This canvas contains an external embed, which is not available in Learning Studio.');
  }
  const elements = candidate.elements.filter((element) => (element as { isDeleted?: unknown }).isDeleted !== true) as ExcalidrawElement[];
  return {
    type: 'excalidraw',
    version: candidate.version as number,
    source: typeof candidate.source === 'string' ? candidate.source : SCENE_SOURCE,
    elements,
    appState: candidate.appState,
    files: {},
  };
}

export function canvasTextOutline(elements: readonly ExcalidrawElement[]): string[] {
  const labels: string[] = [];
  for (const element of elements) {
    if (element.isDeleted === true) continue;
    if (element.type === 'text') {
      const text = element.text.trim();
      if (text) labels.push(text);
    } else {
      const names: Record<string, string> = {
        rectangle: 'Rectangle', diamond: 'Diamond', ellipse: 'Ellipse', arrow: 'Arrow or connector', line: 'Line', freedraw: 'Freehand stroke', frame: 'Frame', magicframe: 'Frame', embeddable: 'Embedded item', iframe: 'Embedded item', image: 'Image',
      };
      labels.push(names[element.type] ?? 'Drawing element');
    }
  }
  return labels;
}
