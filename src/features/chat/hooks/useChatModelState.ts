import { useMemo } from 'react';

import {
  degradedReasonFor,
  selectIsChatWarming,
  useActiveModels,
  useCloudModelCatalogs,
  useDownloadedModels,
  useLoadedModels,
  useModelWarmupStore,
} from '@/features/model';
import type { ChatModelChoice } from '@/lib/bindings';
import { useSettingsQuery } from '@/shared/settings/useSettingsQuery';
import type { TurnModel } from '@/types/domain/conversation';
import {
  buildChatModelOptions,
  isUnavailableChatModel,
  resolveDefaultChatOption,
  resolveEffectiveChatOption,
  sameModelRef,
} from '@/utils/chat/chatModelSelection';

const DEFAULT_CHOICE: ChatModelChoice = { kind: 'default' };

interface UseChatModelStateOptions {
  conversationModelChoice?: ChatModelChoice | null;
  pinnedModel?: TurnModel;
}

/**
 * Resolves the active chat's effective model, fallback options, degradation
 * status, image capability, and warm-up availability.
 */
export function useChatModelState({
  conversationModelChoice,
  pinnedModel,
}: UseChatModelStateOptions) {
  const { downloadedModels } = useDownloadedModels();
  const { activeModels } = useActiveModels();
  const { catalogs } = useCloudModelCatalogs();
  const loadedModels = useLoadedModels();
  const settings = useSettingsQuery().data;

  const llmSettings = settings?.llm;
  const modelChoice = conversationModelChoice ?? DEFAULT_CHOICE;
  const onDefaultModel = modelChoice.kind === 'default';

  const effectiveModel = useMemo(
    () => resolveEffectiveChatOption(modelChoice, llmSettings, downloadedModels, catalogs, activeModels),
    [modelChoice, llmSettings, downloadedModels, catalogs, activeModels],
  );
  const defaultModelOption = useMemo(
    () => resolveDefaultChatOption(llmSettings, downloadedModels, catalogs, activeModels),
    [llmSettings, downloadedModels, catalogs, activeModels],
  );
  const chatModelOptions = useMemo(
    () => buildChatModelOptions(llmSettings, downloadedModels, catalogs, activeModels),
    [llmSettings, downloadedModels, catalogs, activeModels],
  );

  const effectiveRef = effectiveModel && !isUnavailableChatModel(effectiveModel) ? effectiveModel.ref : null;
  // While a turn runs, the model it is pinned to says whether it fell back to
  // the CPU; otherwise the loaded models do. A choice changed mid-turn is not
  // the pinned model, so only a match counts.
  const degradedReason = pinnedModel && sameModelRef(pinnedModel.model, effectiveRef)
    ? pinnedModel.degraded ?? null
    : degradedReasonFor(effectiveRef, loadedModels);
  const activeModelLabel = effectiveModel?.label ?? null;
  const hasChatModel = effectiveModel !== null;
  // Showing a picture again only helps a model that can see it.
  const chatModelSeesImages = Boolean(
    effectiveModel && !isUnavailableChatModel(effectiveModel) && effectiveModel.seesImages === true,
  );

  // Mask the input while the default model warms up, and while there is no
  // model to answer with. Warm-up is the default model's: a chat on a model
  // of its own neither waits for it nor fails with it.
  const isDefaultWarming = useModelWarmupStore(selectIsChatWarming);
  const defaultWarmupPhase = useModelWarmupStore((state) => state.chat.phase);
  const isChatWarming = onDefaultModel && isDefaultWarming;
  const chatWarmupPhase = onDefaultModel ? defaultWarmupPhase : 'idle';
  const isChatUnavailable = isChatWarming || !hasChatModel;

  return {
    downloadedModels,
    modelChoice,
    effectiveModel,
    defaultModelOption,
    chatModelOptions,
    degradedReason,
    activeModelLabel,
    hasChatModel,
    chatModelSeesImages,
    chatWarmupPhase,
    isChatUnavailable,
  };
}
