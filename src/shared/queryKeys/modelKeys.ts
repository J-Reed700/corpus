export const CLOUD_MODELS_QUERY_KEY = ['cloud-models'] as const;
export const DOWNLOADED_MODELS_QUERY_KEY = ['downloaded-models'] as const;
/** Which remote model connections hold a saved credential. */
export const REMOTE_AUTH_STATUS_QUERY_KEY = ['remote-auth-status'] as const;
/** Whether a utility model's files are present on disk. */
export const UTILITY_MODEL_DOWNLOAD_READY_ROOT = ['utility-model-download-ready'] as const;
export const utilityModelDownloadReadyKey = (modelId: string | undefined) =>
  [...UTILITY_MODEL_DOWNLOAD_READY_ROOT, modelId] as const;
