import type { FileFilterDto } from '@/lib/bindings';

export type CanvasExportKind = 'json' | 'svg' | 'png';

const EXTENSION: Record<CanvasExportKind, string> = { json: 'excalidraw', svg: 'svg', png: 'png' };
const TYPE_NAME: Record<CanvasExportKind, string> = { json: 'Excalidraw drawing', svg: 'SVG image', png: 'PNG image' };

/** The name and type a canvas export is offered under in the save dialog. */
export function canvasFile(title: string, kind: CanvasExportKind): { name: string; filters: FileFilterDto[] } {
  const extension = EXTENSION[kind];
  const stem = (title || 'learning-canvas').replace(/[^a-z0-9-_]+/gi, '-').toLowerCase();
  return { name: `${stem}.${extension}`, filters: [{ name: TYPE_NAME[kind], extensions: [extension] }] };
}

/** A blob's bytes as base64, which is how a command takes them. */
export function base64Of(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',', 2)[1] ?? '');
    reader.onerror = () => reject(reader.error ?? new Error('The drawing could not be read.'));
    reader.readAsDataURL(blob);
  });
}
