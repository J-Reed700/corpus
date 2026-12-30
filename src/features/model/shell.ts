/**
 * Lightweight boot-shell surface for `@/features/model`.
 *
 * Kept separate from `@/features/model` so `App.tsx` and `Layout.tsx` never
 * pull catalog, cloud-model, or download-detail modules into the initial route
 * entry chunk.
 */
export { DownloadsDrawerOnDemand } from './components/Downloads/DownloadsDrawerOnDemand';
export { HeaderDownloadsIndicator } from './components/Downloads/HeaderDownloadsIndicator';
export { FirstRunGate } from './components/FirstRun';
export { RailEnginePill } from './components/RailEnginePill';
export { useDownloadedModelsListener } from './hooks/useDownloadedModels';
export { useDownloadsListener } from './hooks/useDownloads';
export { useDownloadState } from './hooks/useDownloadState';
export { LOADED_MODELS_QUERY_KEY } from './hooks/useLoadedModels';
export { useModelWarmupListener } from './hooks/useModelWarmupListener';
