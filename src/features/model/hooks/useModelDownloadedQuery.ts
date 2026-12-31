import { useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { utilityModelDownloadReadyKey } from '@/shared/queryKeys/modelKeys';

/** Whether a model's files are on disk, checked again every 15 seconds. */
export function useModelDownloadedQuery(modelId: string | undefined, enabled: boolean) {
  const api = useApi();
  return useQuery({
    queryKey: utilityModelDownloadReadyKey(modelId),
    enabled,
    queryFn: async () => {
      const result = await api.isModelDownloaded(modelId!);
      if (!result.ok) throw new Error(result.error);
      return result.data;
    },
    staleTime: 15_000,
    refetchInterval: 15_000,
  });
}
