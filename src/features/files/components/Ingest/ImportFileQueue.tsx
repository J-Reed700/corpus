import type { FC } from 'react';

import { ArrowDown, ArrowUp, X } from 'lucide-react';

import { IconButton } from '@/components/ui/controls/IconButton';
import { Button } from '@/components/ui/primitives/button';
import type { BatchImportFileItem } from '@/features/files/hooks/useBatchFileImportSession';
import { formatDisplayPath } from '@/features/files/model/documentMetadata';
import type { SourceGroup } from '@/lib/bindings';
import { formatBytes } from '@/utils/formatting/formatters';

interface ActiveImportOperation {
  processedFiles: number;
  totalFiles: number;
  currentFile?: string;
  error?: string;
  failedFiles: number;
}

export interface ImportFileQueueProps {
  files: BatchImportFileItem[];
  sourceGroup: SourceGroup | null;
  isImporting: boolean;
  hasActiveJob: boolean;
  activeOperation: ActiveImportOperation | undefined;
  hasJobFiles: boolean;
  onRemoveFile: (path: string) => void;
  onSortByName: () => void;
  onReverseOrder: () => void;
  onMoveFile: (index: number, direction: number) => void;
  onReviewFailures?: () => void;
}

/** Status as plain muted text. No badges, no colored dots. */
const statusLabel = (file: BatchImportFileItem): string => {
  switch (file.status) {
    case 'queued':
      return 'Queued';
    case 'importing':
      return 'Processing…';
    case 'success':
      return 'Imported';
    case 'cancelled':
      return 'Cancelled';
    case 'error':
      return file.errorMessage ? `Failed — ${file.errorMessage}` : 'Failed';
    default:
      return '';
  }
};

interface FileListItemProps {
  position?: number;
  onMove?: (direction: number) => void;
  isLast?: boolean;
  file: BatchImportFileItem;
  onRemove: (path: string) => void;
  disabled?: boolean;
}

const FileListItem: FC<FileListItemProps> = ({
  file,
  onRemove,
  disabled,
  position,
  onMove,
  isLast,
}) => {
  const meta =
    file.size > 0
      ? formatBytes(file.size)
      : formatDisplayPath(file.path) ??
        file.path.slice(0, file.path.length - file.name.length).replace(/[\\/]$/, '');
  const status = statusLabel(file);

  return (
    <div className="flex items-center gap-3 border-b border-border-subtle py-3">
      {position !== undefined && (
        <span className="text-xs tabular-nums text-text-muted">{position + 1}</span>
      )}
      {onMove && (
        <div className="flex shrink-0">
          <IconButton
            label={`Move ${file.name} up`}
            disabled={disabled || position === 0}
            onClick={() => onMove(-1)}
          >
            <ArrowUp />
          </IconButton>
          <IconButton
            label={`Move ${file.name} down`}
            disabled={disabled || isLast}
            onClick={() => onMove(1)}
          >
            <ArrowDown />
          </IconButton>
        </div>
      )}
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm text-text-primary">{file.name}</div>
        {meta && (
          <div className="truncate text-xs text-text-muted" title={file.path}>
            {meta}
          </div>
        )}
        {file.status === 'error' && (
          <p className="mt-1 wrap-break-word text-xs text-danger-fg">{status}</p>
        )}
      </div>
      {status && file.status !== 'error' && (
        <span className="max-w-[240px] shrink-0 truncate text-xs text-text-muted">{status}</span>
      )}
      {!disabled && (file.status === 'pending' || file.status === 'error') && (
        <IconButton label="Remove file" onClick={() => onRemove(file.path)} className="shrink-0">
          <X />
        </IconButton>
      )}
    </div>
  );
};

export const ImportFileQueue: FC<ImportFileQueueProps> = ({
  files,
  sourceGroup,
  isImporting,
  hasActiveJob,
  activeOperation,
  hasJobFiles,
  onRemoveFile,
  onSortByName,
  onReverseOrder,
  onMoveFile,
  onReviewFailures,
}) => {
  const hasJobErrors = files.some((file) => file.status === 'error' && Boolean(file.jobId));
  const errorCount = hasJobErrors
    ? files.reduce((count, file) => count + (file.status === 'error' ? 1 : 0), 0)
    : 0;
  const canReorder = Boolean(sourceGroup?.ordered) && !hasJobFiles;
  const progress = activeOperation?.totalFiles
    ? Math.round((activeOperation.processedFiles / activeOperation.totalFiles) * 100)
    : 0;

  return (
    <>
      {isImporting && hasActiveJob && (
        <div className="mt-4 space-y-1 text-sm text-text-muted" role="status">
          <p className="tabular-nums">
            {activeOperation?.processedFiles ?? 0} of {activeOperation?.totalFiles ?? files.length}{' '}
            files processed · {progress}%
          </p>
          <p>
            {activeOperation?.currentFile
              ? `Processing ${activeOperation.currentFile.split(/[\\/]/).pop()} — extracting text and building search index`
              : 'Preparing PDFs and building search indexes…'}
          </p>
          {activeOperation?.error && <p role="alert">{activeOperation.error}</p>}
          {Boolean(activeOperation?.failedFiles) && <p>{activeOperation?.failedFiles} failed</p>}
        </div>
      )}

      {hasJobErrors && (
        <div role="status" className="mt-4 text-sm text-text-secondary">
          <p>
            {errorCount} {errorCount === 1 ? 'file failed' : 'files failed'}. Details are saved in
            History.
          </p>
          <button
            type="button"
            onClick={onReviewFailures}
            className="mt-1 text-accent underline underline-offset-2"
          >
            Retry or replace failed files
          </button>
        </div>
      )}

      {files.length > 0 && (
        <div className="mt-8">
          <h2 className="pb-2 font-sans text-base font-semibold tracking-[-0.02em] text-text-primary">
            {files.length} {files.length === 1 ? 'file' : 'files'}
            {sourceGroup?.ordered ? ' · reading order' : ''}
          </h2>
          <div className="flex items-center gap-2">
            {sourceGroup?.ordered && (
              <Button variant="ghost" disabled={isImporting || hasJobFiles} onClick={onSortByName}>
                Sort by filename
              </Button>
            )}
            {files.length > 1 && (
              <Button variant="ghost" disabled={isImporting || hasJobFiles} onClick={onReverseOrder}>
                Reverse order
              </Button>
            )}
          </div>
          <div className="border-t border-border-subtle">
            {files.map((file, index) => (
              <FileListItem
                key={file.path}
                file={file}
                position={sourceGroup?.ordered ? index : undefined}
                onMove={canReorder ? (direction) => onMoveFile(index, direction) : undefined}
                isLast={index === files.length - 1}
                onRemove={onRemoveFile}
                disabled={isImporting}
              />
            ))}
          </div>
        </div>
      )}
    </>
  );
};
