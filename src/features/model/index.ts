/**
 * Public surface for `@/features/model`.
 *
 * Note: `ModelSetupModal` is deliberately excluded and lazy-loaded inside
 * `FirstRunGate` so onboarding modal & hardware-probing code never loads on
 * cold boot for returning users.
 */
export { DownloadFailure } from './components/Downloads/DownloadFailure';
export { DownloadsDrawerOnDemand } from './components/Downloads/DownloadsDrawerOnDemand';
export { HeaderDownloadsIndicator } from './components/Downloads/HeaderDownloadsIndicator';
export { InlineDownloadStatus } from './components/Downloads/InlineDownloadStatus';
export { InstalledDownload } from './components/Downloads/InstalledDownload';
export { FirstRunGate } from './components/FirstRun';
export { RecommendationCardBody } from './components/RecommendationCardBody';
export { SeesImagesMark } from './components/SeesImagesMark';
export { useActiveModels } from './hooks/useActiveModels';
export { useAdoptChatModel } from './hooks/useAdoptChatModel';
export { useAggregatedDownloads } from './hooks/useAggregatedDownloads';
export { useCloudModelCatalogs, useCloudModels } from './hooks/useCloudModels';
export {
  downloadedModelsQueryOptions,
  useDownloadedModels,
  useDownloadedModelsListener,
} from './hooks/useDownloadedModels';
export { useDownloadPhase } from './hooks/useDownloadPhase';
export {
  DOWNLOADS_QUERY_KEY,
  useDownloadActions,
  useDownloadsListener,
} from './hooks/useDownloads';
export {
  summarizeModelDownloads,
  useDownloadState,
  type ModelDownloadSummary,
} from './hooks/useDownloadState';
export {
  learningWindowShortfallText,
  useLearningWindowShortfall,
} from './hooks/useLearningWindowShortfall';
export { useLeftoverEmbeddingFiles } from './hooks/useLeftoverEmbeddingFiles';
export {
  degradedReasonFor,
  LOADED_MODELS_QUERY_KEY,
  loadedLocalModelFor,
  useLoadedModels,
} from './hooks/useLoadedModels';
export { useModelCatalog } from './hooks/useModelCatalog';
export { useModelDownloadedQuery } from './hooks/useModelDownloadedQuery';
export { useModelDownloadPath } from './hooks/useModelDownloadPath';
export { useShownFits, type ShownFit } from './hooks/useModelFits';
export { useModelLimits } from './hooks/useModelLimits';
export { useModelVariantsQuery } from './hooks/useModelVariantsQuery';
export { useModelWarmupListener } from './hooks/useModelWarmupListener';
export { useRecommendedChatModels } from './hooks/useRecommendedChatModels';
export { useRemoveDownloadedModel } from './hooks/useRemoveDownloadedModel';
export { useModelCatalogStore } from './stores/modelCatalogStore';
export {
  selectIsChatWarming,
  useModelWarmupStore,
  type RoleWarmupState,
  type WarmupRole,
} from './stores/modelWarmupStore';
export { latestDownloadFor, type DownloadPhase } from './utils/downloadPhase';
export { fitLabel, fitUsage } from './utils/fitText';
