import type { DragEvent, FC } from 'react';

import { Upload } from 'lucide-react';

import { cn } from '@/lib/dom/utils';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

export interface ImportDropZoneProps {
  isDragging: boolean;
  isImporting: boolean;
  onDrop: (event: DragEvent) => Promise<void>;
  onDragOver: (event: DragEvent) => void;
  onDragLeave: (event: DragEvent) => void;
  onSelectFiles: () => Promise<void>;
}

export const ImportDropZone: FC<ImportDropZoneProps> = ({
  isDragging,
  isImporting,
  onDrop,
  onDragOver,
  onDragLeave,
  onSelectFiles,
}) => (
  <div
    className={cn(
      'rounded-xl border border-dashed px-6 py-11 text-center transition-colors duration-fast',
      isDragging
        ? 'border-accent bg-accent-muted/40'
        : 'border-border-default bg-surface/60 hover:border-border-strong',
    )}
    onDrop={handleAsyncEvent(onDrop)}
    onDragOver={onDragOver}
    onDragLeave={onDragLeave}
  >
    <div className="mx-auto mb-3 flex h-10 w-10 items-center justify-center rounded-xl bg-surface text-text-secondary shadow-control">
      <Upload className="h-4 w-4" strokeWidth={1.75} aria-hidden="true" />
    </div>
    <p className="text-sm font-medium text-text-primary">
      Drop files here, or{' '}
      <button
        type="button"
        onClick={handleAsyncEvent(onSelectFiles)}
        disabled={isImporting}
        className="rounded-xs text-accent transition-colors duration-fast hover:underline focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
      >
        choose files
      </button>
    </p>
    <p className="mt-1.5 text-xs text-text-muted">
      PDF, DOCX, RTF, ODT, XLSX, PPTX, TXT, Markdown, HTML, CSV, JSON and code
    </p>
  </div>
);
