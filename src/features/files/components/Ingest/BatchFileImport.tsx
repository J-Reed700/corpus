import type { FC } from 'react';

import { Button } from '@/components/ui/primitives/button';
import { useBatchFileImportSession } from '@/features/files/hooks/useBatchFileImportSession';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

import { ImportDropZone } from './ImportDropZone';
import { ImportFileQueue } from './ImportFileQueue';
import { ImportScopeFields } from './ImportScopeFields';
import { LibraryFilePicker } from './LibraryFilePicker';
import { RelatedSourceOptions } from './RelatedSourceOptions';

interface BatchFileImportProps {
  onImportComplete?: (results: { successful: number; failed: number }) => void;
  onClose?: () => void;
  onReviewFailures?: () => void;
}

export const BatchFileImport: FC<BatchFileImportProps> = ({
  onImportComplete,
  onClose,
  onReviewFailures,
}) => {
  const session = useBatchFileImportSession({ onImportComplete, onClose });
  const hasJobFiles = session.files.some((file) => Boolean(file.jobId));
  const hasLocalErrors = session.files.some((file) => file.status === 'error' && !file.jobId);

  return (
    <div>
      {session.historyError && (
        <p role="alert" className="mb-4 text-sm text-text-secondary">
          Previous import results could not be loaded: {session.historyError}. Open History to
          refresh their status.
        </p>
      )}

      <ImportDropZone
        isDragging={session.isDragging}
        isImporting={session.isImporting}
        onDrop={session.handleDrop}
        onDragOver={session.handleDragOver}
        onDragLeave={session.handleDragLeave}
        onSelectFiles={session.handleFileSelect}
      />

      <ImportScopeFields
        selectedSpaceId={session.selectedSpaceId}
        onSelectSpace={session.handleSelectSpace}
        spaces={session.spaces}
        spacesLoading={session.spacesLoading}
        selectedCollectionId={session.selectedCollectionId}
        onSelectCollection={session.setSelectedCollectionId}
        manualCollections={session.manualCollections}
        collectionsError={session.collectionsError}
        onRetryCollections={session.retryCollections}
        disabled={session.isImporting}
      />

      <LibraryFilePicker disabled={session.isImporting} onAdd={session.addFilePaths} />

      {!session.isImporting && hasJobFiles && (
        <div className="mt-4 space-y-1">
          <Button variant="secondary" onClick={session.startNewImport}>
            Start a new import
          </Button>
          <p className="text-xs text-text-muted">
            Configure a different book or source. Previous import results and retries stay in
            History.
          </p>
        </div>
      )}

      <RelatedSourceOptions
        value={session.sourceGroup}
        onChange={session.setSourceGroup}
        disabled={session.isImporting || hasJobFiles}
      />

      <ImportFileQueue
        files={session.files}
        sourceGroup={session.sourceGroup}
        isImporting={session.isImporting}
        hasActiveJob={Boolean(session.currentJobId)}
        activeOperation={session.activeOperation}
        hasJobFiles={hasJobFiles}
        onRemoveFile={session.handleRemoveFile}
        onSortByName={session.sortFilesByName}
        onReverseOrder={session.reverseFiles}
        onMoveFile={session.moveFile}
        onReviewFailures={onReviewFailures}
      />

      <div className="mt-6 flex shrink-0 items-center justify-end gap-2">
        <Button
          variant="ghost"
          onClick={handleAsyncEvent(session.handleCancel)}
          disabled={session.isCancelling || (session.isImporting && !session.currentJobId)}
        >
          {session.isCancelling ? 'Cancelling…' : 'Cancel'}
        </Button>
        <Button onClick={handleAsyncEvent(session.handleStartImport)} disabled={!session.canImport}>
          {session.isImporting
            ? 'Importing…'
            : session.selectedCount > 0
              ? `${hasLocalErrors ? 'Retry' : 'Import'} ${session.selectedCount} ${session.selectedCount === 1 ? 'file' : 'files'}`
              : 'Import'}
        </Button>
      </div>
    </div>
  );
};
