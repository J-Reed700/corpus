import { useCallback, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { toast } from '@/stores/toastStore';

import { repositoryQueryOptions } from '../api/queries';
import { repositoryPath } from '../model/paths';

/**
 * "Choose a folder…": the system folder picker, then the repository that
 * contains what was picked, opened on the start screen. A folder inside no
 * repository is said so, and nothing changes.
 */
export function useChooseRepository() {
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useAppNavigate();
  const [choosing, setChoosing] = useState(false);

  const choose = useCallback(async (): Promise<void> => {
    setChoosing(true);
    try {
      const pickedResult = await api.gitReviewPickFolder();
      if (!pickedResult.ok) {
        toast.error("Couldn't open that folder", { message: pickedResult.error });
        return;
      }
      const picked = pickedResult.data;
      if (!picked) return;
      try {
        const repository = await queryClient.fetchQuery(repositoryQueryOptions(picked, api));
        navigate(repositoryPath(repository.root));
      } catch (error) {
        toast.error("Couldn't open that folder", { message: error instanceof Error ? error.message : String(error) });
      }
    } finally {
      setChoosing(false);
    }
  }, [api, navigate, queryClient]);

  return { choose, choosing };
}
