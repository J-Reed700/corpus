import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query';

import { useApi } from '@/contexts/ApiContext';
import VaultAPI, { type ApiClient } from '@/lib/api/api';
import type { JsonValue, UpdateSettingsRequest } from '@/lib/bindings';
import { ACTIVE_MODELS_QUERY_KEY, SETTINGS_QUERY_KEY } from '@/lib/query/queryClient';
import { LEARNING_CLAIM_REVIEW_ROOT, LEARNING_COURSE_INDEX_ROOT } from '@/shared/queryKeys/learningQueryKeys';
import { CLOUD_MODELS_QUERY_KEY, DOWNLOADED_MODELS_QUERY_KEY, REMOTE_AUTH_STATUS_QUERY_KEY } from '@/shared/queryKeys/modelKeys';
import { useAppearanceStore } from '@/stores/appearanceStore';
import type { AppSettings } from '@/types/api/settings';

export { SETTINGS_QUERY_KEY };

export const settingsQueryOptions = (api: ApiClient = VaultAPI) =>
  queryOptions<AppSettings>({
    queryKey: SETTINGS_QUERY_KEY,
    queryFn: async () => {
      const result = await api.getSettings();
      if (!result.ok) {
        throw new Error(result.error);
      }
      return result.data;
    },
    staleTime: 60_000,
  });

export function useSettingsQuery() {
  const api = useApi();
  return useQuery(settingsQueryOptions(api));
}

function toJsonValue(value: unknown): JsonValue | undefined {
  if (value === undefined) return undefined;
  if (value === null || typeof value === 'boolean' || typeof value === 'number' || typeof value === 'string') {
    return value;
  }
  if (Array.isArray(value)) {
    const out: JsonValue[] = [];
    for (const item of value) {
      const converted = toJsonValue(item);
      if (converted !== undefined) out.push(converted);
    }
    return out;
  }
  if (typeof value === 'object') {
    return toJsonRecord(value);
  }
  return undefined;
}

/** Convert a typed settings patch object to a wire `Record<string, JsonValue>` without unsafe casts. */
export function toJsonRecord(value: object): Record<string, JsonValue> {
  const out: Record<string, JsonValue> = {};
  for (const [key, entry] of Object.entries(value)) {
    const converted = toJsonValue(entry);
    if (converted !== undefined) {
      out[key] = converted;
    }
  }
  return out;
}

export type UpdateSettingsArgs = {
  category?: UpdateSettingsRequest['category'];
  updates: object;
};

export function useUpdateSettingsMutation() {
  const api = useApi();
  const queryClient = useQueryClient();
  return useMutation<AppSettings, Error, UpdateSettingsArgs>({
    mutationFn: async (args) => {
      const payload: UpdateSettingsRequest = {
        category: args.category ?? null,
        updates: toJsonRecord(args.updates),
      };
      const result = await api.updateSettings(payload);
      if (!result.ok) {
        throw new Error(result.error);
      }
      return result.data;
    },
    onSuccess: (data) => {
      const previous = queryClient.getQueryData<AppSettings>(SETTINGS_QUERY_KEY);
      const llmChanged = JSON.stringify(previous?.llm) !== JSON.stringify(data.llm);
      const checkerChanged = JSON.stringify(previous?.llm.learningModel) !== JSON.stringify(data.llm.learningModel);
      const externalDirsChanged =
        JSON.stringify(previous?.llm.externalModelDirectories) !== JSON.stringify(data.llm.externalModelDirectories);
      // The command answers with the whole persisted document, so seed the
      // cache with it for an immediate render, then invalidate so the next
      // read is the repository's own answer rather than this response.
      queryClient.setQueryData(SETTINGS_QUERY_KEY, data);
      void queryClient.invalidateQueries({ queryKey: SETTINGS_QUERY_KEY });
      if (llmChanged) void queryClient.invalidateQueries({ queryKey: ACTIVE_MODELS_QUERY_KEY });
      if (checkerChanged) void queryClient.invalidateQueries({ queryKey: LEARNING_CLAIM_REVIEW_ROOT });
      if (externalDirsChanged) void queryClient.invalidateQueries({ queryKey: DOWNLOADED_MODELS_QUERY_KEY });
    },
  });
}

/**
 * Settings writes that replace the document wholesale. Each answers with the
 * command's result; a success refreshes the settings cache so every tab reads
 * the backend's state.
 */
export function useSettingsTransfer() {
  const api = useApi();
  const queryClient = useQueryClient();
  const refreshOnSuccess = (result: { ok: boolean }) => {
    if (result.ok) {
      void queryClient.invalidateQueries({ queryKey: SETTINGS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: ACTIVE_MODELS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: DOWNLOADED_MODELS_QUERY_KEY });
      void queryClient.invalidateQueries({ queryKey: LEARNING_CLAIM_REVIEW_ROOT });
      void queryClient.invalidateQueries({ queryKey: REMOTE_AUTH_STATUS_QUERY_KEY });
    }
  };
  const reset = useMutation({
    mutationFn: () => api.resetSettings(),
    onSuccess: (result) => {
      // The palette is kept on this device and is not in a settings file, so
      // only a reset touches it; an import has nothing to put in its place.
      if (result.ok) useAppearanceStore.getState().reset();
      refreshOnSuccess(result);
    },
  });
  const importJson = useMutation({
    mutationFn: (json: string) => api.importSettings(json, false),
    onSuccess: refreshOnSuccess,
  });
  const exportJson = useMutation({ mutationFn: () => api.exportSettings() });
  return { resetSettings: reset.mutateAsync, importSettings: importJson.mutateAsync, exportSettings: exportJson.mutateAsync };
}

/**
 * Stores a cloud provider's API key in the system keychain, never in the
 * settings document, or removes it. Each answers with the command's result.
 */
export function useCloudApiKeyMutation() {
  const api = useApi();
  const queryClient = useQueryClient();
  const refreshProvider = async (provider: string) => {
    const queryKey = [...CLOUD_MODELS_QUERY_KEY, provider];
    // Discard an old key's in-flight response and cached list before the
    // new credential is used, including when the replacement is invalid.
    await queryClient.cancelQueries({ queryKey });
    void queryClient.resetQueries({ queryKey });
    void queryClient.invalidateQueries({ queryKey: SETTINGS_QUERY_KEY });
    void queryClient.invalidateQueries({ queryKey: ACTIVE_MODELS_QUERY_KEY });
    void queryClient.invalidateQueries({ queryKey: LEARNING_COURSE_INDEX_ROOT });
  };
  const save = useMutation({
    mutationFn: ({ provider, key }: { provider: string; key: string }) =>
      api.setCloudApiKey(provider, key),
    onSuccess: async (result, { provider }) => {
      if (result.ok) await refreshProvider(provider);
    },
  });
  const remove = useMutation({
    mutationFn: ({ provider }: { provider: string }) => api.removeCloudApiKey(provider),
    onSuccess: async (result, { provider }) => {
      if (result.ok) await refreshProvider(provider);
    },
  });
  return { setCloudApiKey: save.mutateAsync, removeCloudApiKey: remove.mutateAsync };
}
