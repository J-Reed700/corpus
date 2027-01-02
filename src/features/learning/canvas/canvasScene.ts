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

const PERSISTED_APP_STATE = ['viewBackgroundColor', 'theme', 'gridSize'] as const;

type ExcalidrawSerializer = (
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
  type: 'local' | 'database',
) => string;

let cachedSerializer: ExcalidrawSerializer | null = null;

/** Registers the lazily-loaded Excalidraw serializer once `CanvasSurface` has loaded `@excalidraw/excalidraw`. */
export function registerExcalidrawSerializer(serializer: ExcalidrawSerializer): void {
  cachedSerializer = serializer;
}

/** Creates an empty Excalidraw scene payload without loading `@excalidraw/excalidraw`. */
export function createEmptyCanvasScene(): string {
  const scene: CanvasScene = {
    type: 'excalidraw',
    version: 2,
    source: 'Sourcework Learning Studio',
    elements: [],
    appState: {},
    files: {},
  };
  return JSON.stringify(scene);
}

function validateElementsForCanvas(elements: readonly ExcalidrawElement[], files: BinaryFiles): void {
  if (Object.keys(files).length > 0 || elements.some((element) => element.type === 'image')) {
    throw new Error('Images cannot be added to this canvas yet. You can still draw shapes, lines, and text.');
  }
  if (elements.some((element) => element.type === 'embeddable' || element.type === 'iframe')) {
    throw new Error('External embeds aren’t available on Canvas. You can still draw shapes, lines, and text.');
  }
}

function buildStableSceneJson(
  serializer: ExcalidrawSerializer,
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
): string {
  const official = JSON.parse(serializer(elements, appState, {}, 'database')) as CanvasScene;
  const stableState = Object.fromEntries(
    PERSISTED_APP_STATE.flatMap((key) => (appState[key] === undefined ? [] : [[key, appState[key]]])),
  );
  const scene: CanvasScene = {
    type: 'excalidraw',
    version: official.version,
    source: 'Sourcework Learning Studio',
    elements: official.elements.filter((element) => !element.isDeleted),
    appState: stableState,
    files: {},
  };
  return JSON.stringify(scene);
}

/**
 * Dynamically imports `@excalidraw/excalidraw`'s `serializeAsJSON` on demand so
 * empty Canvas panels never eagerly pull Excalidraw into the chunk graph.
 */
export async function serializeCanvasScene(
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
): Promise<string> {
  validateElementsForCanvas(elements, files);
  const mod = await import('@excalidraw/excalidraw');
  cachedSerializer = mod.serializeAsJSON;
  return buildStableSceneJson(mod.serializeAsJSON, elements, appState);
}

/**
 * Synchronous serializer for already-mounted `CanvasSurface` flush calls (e.g.
 * unmount/navigation flushes) after Excalidraw has been loaded.
 */
export function serializeCanvasSceneSync(
  elements: readonly ExcalidrawElement[],
  appState: Partial<AppState>,
  files: BinaryFiles,
): string {
  validateElementsForCanvas(elements, files);
  if (cachedSerializer) {
    return buildStableSceneJson(cachedSerializer, elements, appState);
  }
  const stableState = Object.fromEntries(
    PERSISTED_APP_STATE.flatMap((key) => (appState[key] === undefined ? [] : [[key, appState[key]]])),
  );
  const scene: CanvasScene = {
    type: 'excalidraw',
    version: 2,
    source: 'Sourcework Learning Studio',
    elements: elements.filter((element) => !element.isDeleted),
    appState: stableState,
    files: {},
  };
  return JSON.stringify(scene);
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
    source: typeof candidate.source === 'string' ? candidate.source : 'Sourcework Learning Studio',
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
