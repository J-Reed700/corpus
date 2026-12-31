import { useRef } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { BATCH_IMPORT_JOBS } from '@/features/batch';
import { isJobFinished, useJobStatus } from '@/shared/jobs/jobs';
import { invalidateAfterLibraryMutation, LIBRARY_DOCUMENTS_QUERY_KEY } from '@/shared/queryKeys/libraryKeys';

/**
 * Keeps the library current while an import runs, whichever screen started it.
 * Each report may mean a new document, so the list is read again; reports that
 * arrive during a read are answered by one more after it, so a large import
 * costs one read at a time. The end of an import refreshes everything a new
 * document shows up in, a cancelled one included: what it had finished stays.
 * Mount once, at the app root.
 */
export function useLibraryRefreshDuringImports(): void {
  const queryClient = useQueryClient();
  const reading = useRef(false);
  const readAgain = useRef(false);

  const refreshDocuments = async (): Promise<void> => {
    if (reading.current) {
      readAgain.current = true;
      return;
    }
    reading.current = true;
    try {
      do {
        readAgain.current = false;
        await queryClient.invalidateQueries({ queryKey: LIBRARY_DOCUMENTS_QUERY_KEY }, { cancelRefetch: false });
      } while (readAgain.current);
    } finally {
      reading.current = false;
    }
  };

  useJobStatus((job) => {
    if (!BATCH_IMPORT_JOBS.has(job.kind)) return;
    if (isJobFinished(job)) {
      void invalidateAfterLibraryMutation(queryClient, { includeSpaces: true });
    } else {
      void refreshDocuments();
    }
  });
}
