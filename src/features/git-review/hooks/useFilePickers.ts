import { useCallback, useState } from 'react';

import { useApi } from '@/contexts/ApiContext';
import { toast } from '@/stores/toastStore';

/**
 * Native file/folder pickers and text-file loader for Review dialogs, keeping
 * views free of direct native plugin or raw client calls.
 */
export function useFilePickers() {
  const api = useApi();
  const [picking, setPicking] = useState(false);

  const pickFile = useCallback(async (): Promise<string | null> => {
    setPicking(true);
    try {
      const result = await api.gitReviewPickFile();
      if (!result.ok) {
        toast.error("Couldn't pick that file", { message: result.error });
        return null;
      }
      return result.data;
    } finally {
      setPicking(false);
    }
  }, [api]);

  const pickFolder = useCallback(async (): Promise<string | null> => {
    setPicking(true);
    try {
      const result = await api.gitReviewPickFolder();
      if (!result.ok) {
        toast.error("Couldn't pick that folder", { message: result.error });
        return null;
      }
      return result.data;
    } finally {
      setPicking(false);
    }
  }, [api]);

  const readRubricFile = useCallback(async (): Promise<string | null> => {
    setPicking(true);
    try {
      const result = await api.gitReviewPickRubricFile();
      if (!result.ok) {
        toast.error("Couldn't read that file", { message: result.error });
        return null;
      }
      return result.data;
    } finally {
      setPicking(false);
    }
  }, [api]);

  return { pickFile, pickFolder, readRubricFile, picking };
}
