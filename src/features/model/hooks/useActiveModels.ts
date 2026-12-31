import { keepPreviousData, useQuery } from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import { downloadedModelsQueryOptions } from '@/features/model/hooks/useDownloadedModels';
import type { ActiveModels } from '@/lib/bindings';
import { ACTIVE_MODELS_QUERY_KEY } from '@/lib/query/queryClient';
import { useSettingsQuery } from '@/shared/settings/useSettingsQuery';

/**
 * What a chat on the Settings default and utility work run on, as the backend
 * decides it. Kept current via explicit invalidations of `ACTIVE_MODELS_QUERY_KEY`
 * whenever LLM settings, downloaded models, or model roles change.
 */
export function useActiveModels() {
  const api = useApi();
  const settingsQuery = useSettingsQuery();
  const modelsQuery = useQuery(downloadedModelsQueryOptions(api));
  const { data, isPending, error } = useQuery<ActiveModels>({
    queryKey: ACTIVE_MODELS_QUERY_KEY,
    queryFn: async () => {
      const result = await api.getActiveModels();
      if (!result.ok) throw new Error(result.error);
      return result.data;
    },
    placeholderData: keepPreviousData,
    enabled: settingsQuery.data !== undefined && modelsQuery.data !== undefined,
  });
  return { activeModels: data ?? null, isPending, error };
}
