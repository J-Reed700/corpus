import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent } from 'react';

import { useApi } from '@/contexts/ApiContext';
import {
  assignCollectionDocumentsFromOperation,
  claimFileImportCompletionNotification,
  clearFileImportCompletionNotification,
  markFileImportCompletionHandled,
  registerJobCollectionWatcher,
} from '@/features/files/hooks/batchFileImportWatcher';
import { chooseFiles } from '@/features/files/hooks/filePickers';
import {
  useCustomCollectionActions,
  useCustomCollectionsQuery,
} from '@/features/files/hooks/useCustomCollectionsQuery';
import { hasUnsettledItems, useIndexing } from '@/features/files/hooks/useIndexing';
import { useNativeFileDrop } from '@/features/files/hooks/useNativeFileDrop';
import { useBatchFileImportStore } from '@/features/files/stores/batchFileImportStore';
import { useSpacesQuery } from '@/features/spaces';
import { useToast } from '@/hooks/ui/useToast';
import type { SourceGroup } from '@/lib/bindings';
import { getErrorMessage } from '@/lib/errors/errorUtils';
import { useConversationsStore } from '@/shared/conversations/conversationsStore';
import type { ConversationSpaceDto } from '@/types';
import type { CustomCollection } from '@/types/domain/fileBrowser';
import { filterIndexablePaths, validateIndexablePath } from '@/utils/files/indexingFileValidation';
import { mimeTypeForPath } from '@/utils/files/mimeTypes';

export interface BatchImportFileItem {
  path: string;
  name: string;
  size: number;
  type: string;
  status: 'pending' | 'queued' | 'importing' | 'success' | 'cancelled' | 'error';
  errorMessage?: string;
  jobId?: string;
}

export interface ManualCollectionOption {
  id: string;
  label: string;
}

export interface UseBatchFileImportSessionOptions {
  onImportComplete?: (results: { successful: number; failed: number }) => void;
  onClose?: () => void;
}

const isRetryableStatus = (status: BatchImportFileItem['status']): boolean =>
  status === 'pending' || status === 'error';
const EMPTY_CUSTOM_COLLECTIONS: CustomCollection[] = [];
const EMPTY_SPACES: ConversationSpaceDto[] = [];

function flattenManualCollections(customCollections: CustomCollection[]): ManualCollectionOption[] {
  const byId = new Map(customCollections.map((collection) => [collection.id, collection]));
  const buildLabel = (collection: CustomCollection): string => {
    const labels = [collection.name];
    const seen = new Set<string>([collection.id]);
    let parentId = collection.parentId;
    while (parentId) {
      if (seen.has(parentId)) break;
      const parent = byId.get(parentId);
      if (!parent) break;
      labels.unshift(parent.name);
      seen.add(parentId);
      parentId = parent.parentId;
    }
    return labels.join(' / ');
  };

  return customCollections
    .filter((collection) => collection.kind === 'manual')
    .map((collection) => ({
      id: collection.id,
      label: buildLabel(collection),
    }))
    .sort((a, b) => a.label.localeCompare(b.label));
}

function buildFileItem(path: string): BatchImportFileItem {
  const name = path.split(/[\\/]/).pop() || path;
  const type = mimeTypeForPath(path) || 'application/octet-stream';
  return { path, name, size: 0, type, status: 'pending' };
}

/**
 * Owns batch file import workflow state, native + HTML5 file drop handling,
 * space/collection scoping, job submission, cancellation, history restore, and
 * operation reconciliation.
 */
export function useBatchFileImportSession({
  onImportComplete,
  onClose,
}: UseBatchFileImportSessionOptions) {
  const api = useApi();
  const { startBatchImport, cancelBatchImport, getOperation, operations, historyError } = useIndexing();
  const { toast } = useToast();
  const selectedConversationSpaceId = useConversationsStore((state) => state.selectedSpaceId);
  const collectionsQuery = useCustomCollectionsQuery();
  const customCollections = collectionsQuery.data ?? EMPTY_CUSTOM_COLLECTIONS;
  const collectionActions = useCustomCollectionActions();
  const spacesQuery = useSpacesQuery();
  const spaces = spacesQuery.data ?? EMPTY_SPACES;

  const [sourceGroup, setSourceGroup] = useState<SourceGroup | null>(null);
  const [files, setFiles] = useState<BatchImportFileItem[]>([]);
  const [isImporting, setIsImporting] = useState(false);
  const [isCancelling, setIsCancelling] = useState(false);
  const [currentJobId, setCurrentJobId] = useState<string | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [selectedSpaceId, setSelectedSpaceId] = useState('');
  const [hasCustomizedSpaceScope, setHasCustomizedSpaceScope] = useState(false);
  const selectedCollectionId = useBatchFileImportStore((state) => state.selectedCollectionId);
  const setSelectedCollectionId = useBatchFileImportStore((state) => state.setSelectedCollectionId);
  const restoredImport = useRef(false);

  const selectedCount = files.filter((file) => isRetryableStatus(file.status) && !file.jobId).length;
  const canImport = selectedCount > 0 && !isImporting && (!sourceGroup || Boolean(sourceGroup.title.trim()));
  const manualCollections = useMemo(
    () => flattenManualCollections(customCollections),
    [customCollections],
  );

  const addFilePaths = useCallback(
    (paths: string[]) => {
      const { accepted, rejected } = filterIndexablePaths(paths);
      if (rejected.length > 0) {
        const rejectedNames = rejected
          .map(({ path }) => path.split(/[\\/]/).pop() || path)
          .slice(0, 3);
        const summary =
          rejected.length > 3
            ? `${rejectedNames.join(', ')} and ${rejected.length - 3} more`
            : rejectedNames.join(', ');
        toast.error(`Unsupported file type(s): ${summary}`);
      }

      setFiles((prev) => {
        const existing = new Set(prev.map((file) => file.path));
        const dedupedAccepted = accepted.filter((path) => {
          if (existing.has(path)) return false;
          existing.add(path);
          return true;
        });
        return [...prev, ...dedupedAccepted.map(buildFileItem)];
      });
    },
    [toast],
  );

  useNativeFileDrop({
    onDraggingChange: setIsDragging,
    onPathsDropped: addFilePaths,
  });

  const handleFileSelect = useCallback(async () => {
    try {
      const selectedPaths = await chooseFiles(api);
      addFilePaths(selectedPaths);
    } catch (error) {
      toast.error(`Couldn't choose files: ${getErrorMessage(error)}`);
    }
  }, [addFilePaths, api, toast]);

  const handleDragOver = useCallback((e: DragEvent) => {
    e.preventDefault();
    setIsDragging(true);
  }, []);

  const handleDragLeave = useCallback((e: DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
  }, []);

  const handleDrop = useCallback(
    async (e: DragEvent) => {
      e.preventDefault();
      setIsDragging(false);

      const droppedPaths: string[] = [];
      if (e.dataTransfer?.files?.length) {
        for (const file of Array.from(e.dataTransfer.files)) {
          const filePath = (file as File & { path?: string }).path;
          if (filePath) {
            droppedPaths.push(filePath);
          } else {
            const validation = validateIndexablePath(file.name);
            if (!validation.ok) {
              toast.error(`Unsupported file type: ${file.name}`);
            } else {
              toast.error(
                `Dropped file "${file.name}" is missing a filesystem path. Please use the file picker.`,
              );
            }
          }
        }
      }

      if (droppedPaths.length > 0) {
        addFilePaths(droppedPaths);
      }
    },
    [addFilePaths, toast],
  );

  useEffect(() => {
    if (hasCustomizedSpaceScope) return;
    if (!selectedSpaceId && selectedConversationSpaceId) {
      setSelectedSpaceId(selectedConversationSpaceId);
    }
  }, [hasCustomizedSpaceScope, selectedConversationSpaceId, selectedSpaceId]);

  const handleSelectSpace = useCallback((spaceId: string) => {
    setHasCustomizedSpaceScope(true);
    setSelectedSpaceId(spaceId);
  }, []);

  const handleRemoveFile = useCallback((path: string) => {
    setFiles((prev) => prev.filter((f) => f.path !== path));
  }, []);

  const sortFilesByName = useCallback(() => {
    setFiles((current) =>
      [...current].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })),
    );
  }, []);

  const reverseFiles = useCallback(() => {
    setFiles((current) => [...current].reverse());
  }, []);

  const moveFile = useCallback((index: number, direction: number) => {
    setFiles((current) => {
      const next = [...current];
      const target = index + direction;
      if (target < 0 || target >= next.length) return current;
      [next[index], next[target]] = [next[target], next[index]];
      return next;
    });
  }, []);

  const handleStartImport = useCallback(async () => {
    if (!canImport) return;

    const retryableFiles = files.filter((file) => isRetryableStatus(file.status) && !file.jobId);
    const filePaths = retryableFiles.map((file) => file.path);
    // Files can be added while the submit is in flight; only these belong to it.
    const submittedPaths = new Set(filePaths);

    try {
      setIsImporting(true);
      const collectionIdForRun = selectedCollectionId;
      const result = sourceGroup
        ? await startBatchImport(filePaths, selectedSpaceId || undefined, { sourceGroup })
        : await startBatchImport(filePaths, selectedSpaceId || undefined);

      if (result.ok && result.data) {
        clearFileImportCompletionNotification(result.data);
        if (collectionIdForRun) {
          registerJobCollectionWatcher({
            jobId: result.data,
            collectionId: collectionIdForRun,
            api,
            addDocuments: collectionActions.addDocuments,
          });
        }
        setCurrentJobId(result.data);

        setFiles((prev) =>
          prev.map((f) =>
            submittedPaths.has(f.path) && isRetryableStatus(f.status) && !f.jobId
              ? { ...f, jobId: result.data, status: 'queued' as const, errorMessage: undefined }
              : f,
          ),
        );
      } else {
        const detail: unknown = !result.ok ? result.details?.details : undefined;
        throw new Error(
          typeof detail === 'string' && detail.trim()
            ? detail
            : result.ok
              ? 'Import did not return a job ID'
              : result.error,
        );
      }
    } catch (error) {
      console.error('[BatchFileImport] Import failed:', error);
      const errorMsg = getErrorMessage(error);
      setIsImporting(false);
      setFiles((prev) =>
        prev.map((f) =>
          !submittedPaths.has(f.path) || f.jobId || f.status === 'success'
            ? f
            : { ...f, status: 'error' as const, errorMessage: errorMsg },
        ),
      );
    }
  }, [
    api,
    canImport,
    collectionActions.addDocuments,
    files,
    selectedCollectionId,
    selectedSpaceId,
    sourceGroup,
    startBatchImport,
  ]);

  const startNewImport = useCallback(() => {
    // History owns submitted jobs. Dismissing this preview must not immediately
    // restore the same failed job or reuse its source identity and positions.
    restoredImport.current = true;
    setFiles((current) => current.filter((file) => !file.jobId));
    setCurrentJobId(null);
    setSourceGroup(null);
  }, []);

  const handleCancel = useCallback(async () => {
    if (isImporting && currentJobId) {
      setIsCancelling(true);
      try {
        const result = await cancelBatchImport(currentJobId);
        if (!result.ok) {
          toast.error(`Couldn't cancel import: ${result.error}`);
          return;
        }
        toast.info('Import cancelled');
      } catch (error) {
        toast.error(`Couldn't cancel import: ${getErrorMessage(error)}`);
      } finally {
        setIsCancelling(false);
      }
      return;
    }

    if (onClose) {
      onClose();
    } else {
      startNewImport();
      setFiles([]);
    }
  }, [cancelBatchImport, currentJobId, isImporting, onClose, startNewImport, toast]);

  // Restore failures as well as active work after navigation or a restart.
  useEffect(() => {
    if (restoredImport.current || currentJobId || isImporting || files.length > 0) return;
    const active = Array.from(operations.values()).find(
      (operation) =>
        (['pending', 'processing'].includes(operation.status) || operation.failedFiles > 0) &&
        operation.items?.length,
    );
    if (!active?.items) return;
    restoredImport.current = true;
    const isAlreadyFinished =
      !['pending', 'processing'].includes(active.status) || Boolean(active.restoredFromHistory);
    if (isAlreadyFinished) {
      markFileImportCompletionHandled(active.id);
    }
    setFiles(
      active.items.map((item) => ({
        ...buildFileItem(item.target || item.url || ''),
        jobId: active.id,
      })),
    );
    setCurrentJobId(active.id);
    setIsImporting(!isAlreadyFinished);
  }, [operations, currentJobId, isImporting, files.length]);

  // Watch operation progress and completion
  useEffect(() => {
    if (!currentJobId) return;

    const operation = getOperation(currentJobId);
    if (!operation) return;

    if (operation.items && operation.items.length > 0) {
      const itemsByTarget = new Map(
        operation.items.map((entry) => [entry.target ?? entry.url ?? '', entry] as const),
      );
      setFiles((prev) => {
        let changed = false;
        const next = prev.map((file) => {
          const item = itemsByTarget.get(file.path);
          if (!item) return file;

          const normalized = item.status.toLowerCase();
          const nextStatus: BatchImportFileItem['status'] =
            normalized === 'completed'
              ? 'success'
              : normalized === 'failed'
                ? 'error'
                : normalized === 'cancelled'
                  ? 'cancelled'
                  : normalized === 'pending'
                    ? 'queued'
                    : 'importing';

          const errorMessage =
            item.errorMessage || (nextStatus === 'error' ? 'Import failed' : undefined);
          if (file.status === nextStatus && file.errorMessage === errorMessage) return file;
          changed = true;
          return { ...file, status: nextStatus, errorMessage };
        });
        return changed ? next : prev;
      });
    } else {
      // Aggregate counts cannot identify which files succeeded. Only mark all
      // successful when the entire job succeeded; otherwise retain uncertainty.
      setFiles((prev) => {
        if (
          operation.status !== 'completed' ||
          operation.failedFiles > 0 ||
          operation.successfulFiles !== operation.totalFiles
        ) {
          return prev;
        }
        const updated = [...prev];
        const processedCount = operation.processedFiles;
        for (let i = 0; i < processedCount && i < updated.length; i++) {
          if (['importing', 'queued'].includes(updated[i].status)) {
            updated[i] = { ...updated[i], status: 'success' };
          }
        }
        return updated;
      });
    }

    assignCollectionDocumentsFromOperation(operation, {
      addDocuments: collectionActions.addDocuments,
      toast,
    });

    if (operation.status === 'completed') {
      setIsImporting(false);
      setCurrentJobId(null);

      if (claimFileImportCompletionNotification(operation.id)) {
        onImportComplete?.({
          successful: operation.successfulFiles,
          failed: operation.failedFiles,
        });
      }
    } else if (operation.status === 'cancelled' && !hasUnsettledItems(operation)) {
      setFiles((prev) =>
        prev.map((file) =>
          ['importing', 'queued'].includes(file.status)
            ? { ...file, status: 'cancelled' as const }
            : file,
        ),
      );
      setIsImporting(false);
      setCurrentJobId(null);
    } else if (operation.status === 'error') {
      console.error('[BatchFileImport] Job failed:', operation.error);
      setIsImporting(false);
      setCurrentJobId(null);
      setFiles((prev) =>
        prev.map((f) => ({
          ...f,
          status: ['importing', 'queued'].includes(f.status) ? ('error' as const) : f.status,
          errorMessage: ['importing', 'queued'].includes(f.status)
            ? operation.error || 'Import failed'
            : f.errorMessage,
        })),
      );

      if (claimFileImportCompletionNotification(operation.id)) {
        onImportComplete?.({
          successful: operation.successfulFiles,
          failed: operation.failedFiles,
        });
      }
    }
  }, [currentJobId, getOperation, onImportComplete, collectionActions, toast]);

  const activeOperation = currentJobId ? getOperation(currentJobId) : undefined;

  return {
    historyError,
    files,
    isImporting,
    isCancelling,
    currentJobId,
    activeOperation,
    isDragging,
    selectedSpaceId,
    handleSelectSpace,
    spaces,
    spacesLoading: spacesQuery.isLoading,
    selectedCollectionId,
    setSelectedCollectionId,
    manualCollections,
    collectionsError: collectionsQuery.error,
    retryCollections: () => {
      void collectionsQuery.refetch();
    },
    sourceGroup,
    setSourceGroup,
    selectedCount,
    canImport,
    addFilePaths,
    handleFileSelect,
    handleDragOver,
    handleDragLeave,
    handleDrop,
    handleRemoveFile,
    sortFilesByName,
    reverseFiles,
    moveFile,
    handleStartImport,
    startNewImport,
    handleCancel,
  };
}
