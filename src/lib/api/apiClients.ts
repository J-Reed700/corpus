/**
 * Domain-partitioned VaultAPI registry.
 *
 * Feature clients are imported type-only here so neither cold boot nor the
 * initial route pulls all 29 clients. Each method dispatches to a per-domain
 * dynamic loader (`CLIENT_LOADERS`) so startup only loads the domains it calls
 * (e.g. `health`, `settings`, `vault`).
 */
import type { activityApi } from '@/features/activity/api/client';
import type { backupApi } from '@/features/backup/api/client';
import type { batchApi } from '@/features/batch/api/client';
import type { cacheApi } from '@/features/cache/api/client';
import type { chatApi } from '@/features/chat/api/client';
import type { compareApi } from '@/features/compare/api/client';
import type { corpusVaultClient } from '@/features/corpus/api/client';
import type { corpusShapeApi } from '@/features/corpus-shape/api/client';
import type { downloadApi } from '@/features/download/api/client';
import type { explorerApi } from '@/features/explorer/api/client';
import type { filesApi } from '@/features/files/api/client';
import type { gitReviewApi } from '@/features/git-review/api/client';
import type { healthApi } from '@/features/health/api/client';
import type { hubVaultClient } from '@/features/hub/api/client';
import type { huggingfaceApi } from '@/features/huggingface/api/client';
import type { journalApi } from '@/features/journal/api/client';
import type { learningApi } from '@/features/learning/api/client';
import type { memoryVaultClient } from '@/features/memory/api/client';
import type { mentionApi } from '@/features/mention/api/client';
import type { modelApi } from '@/features/model/api/client';
import type { qaApi } from '@/features/qa/api/client';
import type { readingApi } from '@/features/reading/api/client';
import type { referencesApi } from '@/features/references/api/client';
import type { searchApi } from '@/features/search/api/client';
import type { settingsApi } from '@/features/settings/api/client';
import type { speechApi } from '@/features/speech/api/client';
import type { studyApi } from '@/features/study/api/client';
import type { transcriptionApi } from '@/features/transcription/api/client';
import type { updatesApi } from '@/features/updates/api/client';
import type { vaultApi } from '@/features/vault/api/client';
import type { webApi } from '@/features/web/api/client';
import type { jobsApi } from '@/shared/jobs/client';

export type ClientMethod = (...args: unknown[]) => Promise<unknown>;

export type DomainClients = {
  activity: typeof activityApi;
  backup: typeof backupApi;
  batch: typeof batchApi;
  cache: typeof cacheApi;
  chat: typeof chatApi;
  compare: typeof compareApi;
  corpus: typeof corpusVaultClient;
  'corpus-shape': typeof corpusShapeApi;
  download: typeof downloadApi;
  explorer: typeof explorerApi;
  files: typeof filesApi;
  'git-review': typeof gitReviewApi;
  health: typeof healthApi;
  hub: typeof hubVaultClient;
  huggingface: typeof huggingfaceApi;
  jobs: typeof jobsApi;
  journal: typeof journalApi;
  learning: typeof learningApi;
  memory: typeof memoryVaultClient;
  mention: typeof mentionApi;
  model: typeof modelApi;
  qa: typeof qaApi;
  reading: typeof readingApi;
  references: typeof referencesApi;
  search: typeof searchApi;
  settings: typeof settingsApi;
  speech: typeof speechApi;
  study: typeof studyApi;
  transcription: typeof transcriptionApi;
  updates: typeof updatesApi;
  vault: typeof vaultApi;
  web: typeof webApi;
};

export type ApiDomain = keyof DomainClients;

type UnionToIntersection<U> =
  (U extends unknown ? (arg: U) => void : never) extends (arg: infer I) => void ? I : never;

type OverlappingKeys<Map extends Record<string, object>> = {
  [D in keyof Map]: {
    [Other in Exclude<keyof Map, D>]: keyof Map[D] & keyof Map[Other];
  }[Exclude<keyof Map, D>];
}[keyof Map];

type NonAsyncDomainMethods<Map extends Record<string, object>> = {
  [D in keyof Map]: {
    [K in keyof Map[D]]: Map[D][K] extends (...args: never[]) => Promise<unknown> ? never : K;
  }[keyof Map[D]];
}[keyof Map];

/**
 * Compile-time collision and async-contract guard across all domain clients.
 * Fails compilation with the offending method name if any two domains declare
 * the same key or any client method does not return a Promise.
 */
export type DisjointMerge<Map extends Record<string, object>> =
  [OverlappingKeys<Map>] extends [never]
    ? [NonAsyncDomainMethods<Map>] extends [never]
      ? UnionToIntersection<Map[keyof Map]>
      : { readonly __nonAsyncVaultApiMethod: NonAsyncDomainMethods<Map> }
    : { readonly __duplicateVaultApiMethod: OverlappingKeys<Map> };

export const DOMAIN_METHODS = {
  activity: [
    'getActivitySnapshot',
  ],
  backup: [
    'createBackup', 'listBackups', 'restoreBackup', 'exportMarkdown', 'exportJson', 'getArchiveStatus',
    'beginArchiveSetup', 'confirmArchiveSetup', 'chooseArchiveDestination', 'setArchiveKeepCount',
    'setArchivePassphrase', 'rotateRecoveryCode', 'disableArchive', 'createArchiveNow', 'restoreArchive',
  ],
  batch: [
    'listBatchJobs', 'deleteBatchJob', 'retryFailedBatchItems', 'getBatchJobStatus', 'cancelBatchJob',
    'startBatchFileImport', 'startBatchUrlImport', 'batchFileImport',
  ],
  cache: [
    'clearCache',
  ],
  chat: [
    'createConversationTangent', 'listConversationTangents', 'createCodeTangent', 'listCodeTangents',
    'listCodeTangentSummaries', 'promoteConversationTangent', 'createConversation',
    'setConversationModelChoice', 'listConversations', 'getConversation', 'getConversationMessages',
    'renameConversation', 'chatWithConversation', 'attachMessageImages', 'releaseMessageImages',
    'restageMessageImage', 'cancelConversationGeneration', 'deleteConversation', 'createConversationSpace',
    'listConversationSpaces', 'createJournal', 'listJournals', 'updateConversationSpace',
    'archiveConversationSpace', 'updateJournal', 'deleteJournal', 'moveConversationToSpace',
    'addConversationToJournal', 'setConversationSaved', 'setConversationBookmarked',
    'setConversationPinned', 'setConversationArchived', 'deleteConversationMessage',
    'bookmarkConversationMessage', 'unbookmarkConversationMessage', 'listMessageBookmarks',
    'listConversationsExplorer', 'listJournalConversations', 'listJournalEntryPins',
    'setJournalEntryPinned', 'listSpaceDocuments', 'listConversationLinkedDocuments',
    'removeConversationLinkedDocument', 'addConversationWebSource', 'listConversationWebSources',
    'removeConversationWebSource', 'listDocumentSpaceMemberships', 'setDocumentSpaceMembership',
    'truncateConversationAfter', 'forkConversation', 'continueInNewConversation', 'regenerateResponse',
    'compactConversation', 'cancelConversationCompaction', 'manageKnowledge', 'getConversationMemory',
    'setDocumentsSpaceMembership', 'addDocumentsToLibrary',
  ],
  compare: [
    'compareDocuments', 'cancelCompareDocuments',
  ],
  corpus: [
    'corpusListSources', 'corpusListEntries', 'corpusReadEntry', 'corpusReadEntryBytes',
    'corpusSearchSource', 'corpusRevealEntry',
  ],
  'corpus-shape': [
    'listClusters', 'clusterVaultRun',
  ],
  download: [
    'pauseDownload', 'resumeDownload', 'startVisionProjectorDownload', 'cancelDownload', 'retryDownload',
    'removeDownload', 'clearCompletedDownloads', 'listDownloads',
  ],
  explorer: [
    'explorerPickFolder', 'explorerResolveRoot', 'explorerListDir', 'explorerReadFile',
    'explorerReadFileBytes', 'explorerSaveFile', 'explorerLocateFile', 'explorerSearch',
    'setConversationExplorerRoot', 'explorerIndexOpen', 'explorerIndexClose',
    'explorerIndexRebuild', 'explorerFoldersList', 'explorerFolderRename',
    'explorerFolderSetPinned', 'explorerFolderSetLastThread', 'explorerFolderSetSettings',
    'explorerFolderDeleteIndex', 'explorerFolderRemove',
  ],
  files: [
    'startIndexing', 'indexFile', 'reindexFile', 'removeIndexedFile', 'deleteDocument', 'renameDocument',
    'getIndexProgress', 'cancelIndexing', 'pauseIndexing', 'resumeIndexing', 'clearIndexingFailure',
    'listCustomCollections', 'createCustomCollection', 'renameCustomCollection', 'deleteCustomCollection',
    'addDocumentsToCustomCollection', 'removeDocumentsFromCustomCollection', 'getIndexingStats',
    'getIndexedFolders', 'getFolderDocuments', 'getIndexingActivities', 'openFile', 'openFileById',
    'getFilePathById',
    'listAllDocuments', 'getDocument', 'readFileContent', 'savedWebArticle', 'readFileBytes',
    'showInFolder', 'getCorpusShape', 'listConversationsCitingDocument', 'selectFile',
    'selectMultipleFiles', 'selectFolder',
  ],
  'git-review': [
    'gitReviewPickFile', 'gitReviewPickFolder', 'gitReviewOpenRepository', 'gitReviewListRefs',
    'gitReviewListCommits', 'gitReviewCreate',
    'gitReviewList', 'gitReviewGet', 'gitReviewSetComparison', 'gitReviewRefresh', 'gitReviewRename',
    'gitReviewSetState', 'gitReviewDelete', 'gitReviewFiles', 'gitReviewFileDiff', 'gitReviewFileAt',
    'gitReviewSetViewed', 'gitReviewPresets', 'gitReviewSavePreset', 'gitReviewDeletePreset',
    'gitReviewReorderPresets', 'gitReviewRepositorySettings', 'gitReviewSetRepositorySettings',
    'gitReviewDiscussions', 'gitReviewAddDiscussion', 'gitReviewAddComment', 'gitReviewEditComment',
    'gitReviewDeleteComment', 'gitReviewSetDiscussionState', 'gitReviewAcceptDrafts',
    'gitReviewDismissDrafts', 'gitReviewInterdiff', 'gitReviewWatch', 'gitReviewUnwatch',
    'gitReviewBindConversation', 'gitReviewComposeHandoff', 'gitReviewMarkSent', 'gitReviewComposeAiPass',
    'gitReviewExportMarkdown', 'gitReviewStartAiPass', 'gitReviewCancelAiPass', 'gitReviewForgeHosts',
    'gitReviewSaveForgeHost', 'gitReviewRemoveForgeHost', 'gitReviewTestForgeHost',
    'gitReviewForgeProjects', 'gitReviewListChangeRequests', 'gitReviewOpenChangeRequest',
    'gitReviewChangeRequest', 'gitReviewTimeline', 'gitReviewSyncForge', 'gitReviewLoadRemoteImage',
    'gitReviewSetPublishMode', 'gitReviewCommentNow', 'gitReviewSubmitForgeReview',
    'gitReviewSetForgeResolved', 'gitReviewPostTimelineComment', 'gitReviewSetLens', 'gitReviewLenses',
    'gitReviewSaveLens', 'gitReviewDeleteLens', 'gitReviewPickRubricFile', 'gitReviewReadRubricFile',
  ],
  health: [
    'initializeDatabase', 'getSystemStats', 'getBackendLogs',
  ],
  hub: [
    'hubListProposals', 'hubPendingProposalCount', 'hubAcceptProposal', 'hubRejectProposal',
    'hubAcceptOwnerProposals', 'hubListClients', 'hubCreateClient', 'hubUpdateClientGrant',
    'hubRotateClientToken', 'hubRevokeClient', 'hubPreviewClientAccess', 'hubPreviewMemoryAccess',
    'hubListVaults', 'hubPreviewSensitivityChange', 'hubSetSpaceSensitivity',
    'hubPreviewDefaultSensitivityChange', 'hubSetDefaultVaultSensitivity', 'hubSetUplinkSpace', 'hubGetHostStatus', 'hubSaveHostConfig',
    'hubStartHost', 'hubStopHost', 'hubGetSpokeStatus', 'hubSaveSpokeConfig', 'hubTestHubConnection',
    'hubUplinkDocument', 'hubStartPullSync', 'hubListAuditEntries', 'hubExportAuditJsonl',
    'hubGetDocumentProvenance', 'hubGetStagingStatus', 'hubSweepStagedBlobs',
  ],
  huggingface: [
    'setHuggingFaceToken', 'getHuggingFaceTokenStatus', 'deleteHuggingFaceToken',
  ],
  jobs: [
    'listJobs',
  ],
  journal: [
    'quickCapture', 'listWorkspaceNotes', 'createWorkspaceNote', 'captureReference', 'updateWorkspaceNote',
    'deleteWorkspaceNote', 'synthesizeJournalEntries', 'getJournalSynthesisResult',
    'markJournalSynthesisApplied', 'dismissJournalSynthesis', 'retryJournalSynthesis',
    'listJournalSyntheses',
  ],
  learning: [
    'listLearningPrograms', 'getLearningPlan', 'previewLearningCurriculumRevision',
    'acceptLearningCurriculumRevision', 'discardLearningCurriculumRevision', 'startLearningDiagnostic',
    'submitLearningDiagnostic', 'skipLearningDiagnostic', 'cancelLearningGenerationJob',
    'retryLearningGenerationJob', 'prioritizeLearningGenerationJob', 'prepareLearningLessons',
    'resetLearningLessonPreparation', 'getLearningProgram', 'getLearningLessonEvidence',
    'getLearningOutlineEvidence', 'getLearningLessonClaimReview', 'resolveLearningClaim',
    'resolveLearningClaims', 'removeLearningTeachingSentences', 'attachLearningClaimEvidence',
    'attachLearningLessonSource', 'settleLearningTeachingFindings', 'resumeLearningLessonReview',
    'captureLearningSourceSnapshot', 'getLearningCheckerAccuracy', 'getLearningProgramVerifierAudit',
    'setLearningProgramVerifierAudit', 'getLearningLessonAudit', 'auditLearningLessonNow',
    'exportLearningCheckerExamples', 'getLearningSourceTrust', 'setSourceTrustOverride',
    'clearSourceTrustOverride', 'listSourceTrustOverrides', 'getSourceTrustCalibration',
    'reassessLearningSourceTrust', 'exportProvenanceEvalExamples', 'generateLearningProgram',
    'repairLearningOutline', 'cancelLearningOutline', 'listLearningOutlineRuns', 'acceptLearningProgram',
    'prepareLearningLesson', 'prepareLearningModule', 'getLearningCoursePlan', 'planLearningCourse',
    'editLearningCoursePlanEntry', 'changeLearningCoursePlanEntries', 'undoLearningCoursePlanEntry',
    'prepareLearningAhead', 'completeLearningLesson', 'getLearningMemory', 'ensureLearningLessonNote',
    'generateLearningCardDrafts', 'saveLearningCardDraft', 'acceptLearningCardDraft',
    'discardLearningCardDraft', 'getLearningCanvasWorkspace', 'createLearningCanvas', 'saveLearningCanvas',
    'createLearningCanvasSnapshot', 'restoreLearningCanvasSnapshot', 'getLearningSourceWorkspace',
    'getLearningSourceVersion', 'searchLearningSources', 'addLearningWebSource',
    'addLearningDocumentSource', 'addLearningTextSource', 'refreshLearningSource',
    'adoptLearningSourceVersion', 'updateLearningSourcePolicy', 'getLearningPracticeWorkspace',
    'getLearningPracticeSession', 'startLearningPracticeSession', 'saveLearningPracticeArtifact',
    'changeLearningPracticeMode', 'openLearningPracticeSource', 'requestLearningTutorResponse',
    'revealLearningPracticeSolution', 'submitLearningPracticeAttempt', 'acceptLearningPracticeProposal',
    'rejectLearningPracticeProposal', 'getLearningAssessmentForm', 'saveLearningAssessmentResponse',
    'interruptLearningAssessmentForm', 'submitLearningAssessmentForm', 'acceptLearningFollowUp',
    'dismissLearningFollowUp', 'getLearningQuizOverview', 'updateLearningQuizSettings',
    'prepareLearningQuizBank', 'startLearningQuiz', 'resumeLearningQuizGrading',
    'contestLearningQuizGrade', 'overrideLearningQuizGrade', 'reportLearningQuizItem',
    'addLearningQuizMissesToRecall', 'getLearningPracticalWorkspace', 'getLearningPracticalDraft',
    'saveLearningPracticalDraft', 'getLearningRuntimeCatalog', 'prepareLearningRuntimePreset',
    'generateLearningPracticalActivity', 'startLearningPracticalRun', 'cancelLearningPracticalRun',
    'startLearningSimulation', 'sendLearningSimulationTurn', 'finishLearningSimulation',
    'getLearningPortabilityWorkspace', 'exportLearningPack', 'pickLearningPackFile', 'previewLearningPackImport',
    'applyLearningPackImport', 'cancelLearningPackImportPreview', 'saveLearningPackAs',
    'exportAllLearningPacks', 'deleteLearningSource', 'reimportLearningSource',
    'createLearningSourceSelector', 'courseIndexStatus', 'courseIndexOpen', 'courseIndexClose',
    'searchLearningSourcesSemantically', 'getLearningRecallWorkspace', 'saveLearningRecallCard',
    'decideLearningRecallDuplicate', 'reviewLearningRecallCard', 'createLearningTangent',
    'listLearningTangents', 'createTutorChat', 'deepenLearningSection', 'critiqueLessonResponse',
    'practiceStartSession', 'practiceGetSession', 'practiceMoveStage', 'practiceCheckPiece',
    'practiceAskHint', 'practiceSendTurn', 'practiceRespond', 'practiceObserveDraft',
    'practiceSetClock', 'practiceSetSetting', 'practiceRevealSolution', 'practiceFinishSession',
    'practiceStartBuild', 'practiceCancelBuild', 'practiceCheckCodingExample',
    'practiceRemoveCodingExample', 'practiceRunCodingInput',
  ],
  memory: [
    'memoryListCatalog', 'memoryGetSummaryCounts', 'memoryListTargets', 'memoryGetDetail', 'memoryCreate',
    'memoryApplyCommand', 'memoryBulkCommand',
  ],
  mention: [
    'getMentionsForDocument', 'getBacklinksForMention',
  ],
  model: [
    'getDownloadedModels', 'isModelDownloaded', 'setActiveChatModel', 'warmUpActiveChatModel',
    'warmUpActiveUtilityModel', 'warmUpLearningModel', 'unloadLocalModel', 'listLoadedModels',
    'warmupStatus', 'lastLearningWindowShortfall', 'setActiveEmbeddingModel', 'setActiveUtilityModel',
    'clearActiveUtilityModel', 'getModelDownloadPath', 'getActiveModels', 'deleteDownloadedModel',
    'downloadModel', 'detectSystemCapabilities', 'getCompatibleModels', 'getAllRecommendedModels',
    'searchModelCatalog', 'getModelVariants', 'refreshModelCatalog', 'clearModelCatalogCache',
    'getModelCatalogStats', 'clearActiveChatModel', 'clearActiveEmbeddingModel', 'checkFirstRunStatus',
    'recommendChatModels', 'readModelFits', 'downloadDefaultEmbeddingModel', 'listLeftoverEmbeddingFiles',
    'removeLeftoverEmbeddingFiles',
  ],
  qa: [
    'generateChatStarters',
  ],
  reading: [
    'getWebPageSnapshot', 'captureWebPageSnapshot', 'listWebPageSnapshots',
  ],
  references: [
    'createPassageReference', 'listPassageReferences', 'updatePassageReference', 'deletePassageReference',
  ],
  search: [
    'searchDocuments', 'searchHybrid', 'findSimilarDocuments', 'getRerankerStatus', 'downloadReranker',
    'removeReranker',
  ],
  settings: [
    'listCloudModels', 'getModelLimits', 'addWatchFolder', 'removeWatchFolder', 'getSettings',
    'updateSettings', 'resetSettings', 'exportSettings', 'importSettings', 'saveTextFile', 'saveBinaryFile', 'openTextFile',
    'testLlamaCppConnection', 'getRemoteAuthHeaderStatus', 'saveRemoteAuthHeaderValue',
    'testOllamaConnection', 'testCustomTool', 'setCloudApiKey', 'removeCloudApiKey', 'getSourcesStatus', 'saveSourceKey',
    'removeSourceKey', 'checkSourcingAddress',
  ],
  speech: [
    'getSpeechStatus', 'synthesizeSpeech',
  ],
  study: [
    'listStudyDecks', 'getStudyDeck', 'generateStudyDeck', 'generateConversationStudyDeck',
    'reviewStudyCard', 'deleteStudyDeck', 'setStudyDeckTarget', 'createInterviewStudyDeck',
    'createStudyDeck', 'addStudyCard', 'deleteStudyCard', 'setStudyCardFormat', 'setStudyCardSuspended',
    'resetStudyCardProgress',
  ],
  transcription: [
    'transcribeSpeech', 'getTranscriptionStatus',
  ],
  updates: [
    'getVersionInfo', 'checkForUpdates',
  ],
  vault: [
    'rescanVault', 'listVaultConflicts', 'dismissVaultConflicts',
  ],
  web: [
    'fetchUrlPreview', 'ingestWebUrl',
  ],
} as const satisfies { [D in ApiDomain]: readonly (keyof DomainClients[D])[] };

type MissingDomainMethods = {
  [D in ApiDomain]: Exclude<keyof DomainClients[D], (typeof DOMAIN_METHODS)[D][number]>;
}[ApiDomain];

type VerifyExhaustive<T, Missing> = [Missing] extends [never]
  ? T
  : { readonly __unmappedVaultApiMethods: Missing };

/** Every feature client merged with compile-time collision and exhaustiveness checks. */
export type VaultClients = VerifyExhaustive<DisjointMerge<DomainClients>, MissingDomainMethods>;

/** O(1) lookup from VaultAPI method name to the domain chunk that implements it. */
export const METHOD_TO_DOMAIN: ReadonlyMap<string, ApiDomain> = new Map(
  (Object.entries(DOMAIN_METHODS) as [ApiDomain, readonly string[]][]).flatMap(
    ([domain, methodNames]) => methodNames.map((methodName) => [methodName, domain] as const),
  ),
);

const asClientRecord = (client: object) => client as unknown as Record<string, ClientMethod>;

/** Per-domain lazy loaders so cold boot only downloads the domains it invokes. */
export const CLIENT_LOADERS: Record<ApiDomain, () => Promise<Record<string, ClientMethod>>> = {
  activity: async () => asClientRecord((await import('@/features/activity/api/client')).activityApi),
  backup: async () => asClientRecord((await import('@/features/backup/api/client')).backupApi),
  batch: async () => asClientRecord((await import('@/features/batch/api/client')).batchApi),
  cache: async () => asClientRecord((await import('@/features/cache/api/client')).cacheApi),
  chat: async () => asClientRecord((await import('@/features/chat/api/client')).chatApi),
  compare: async () => asClientRecord((await import('@/features/compare/api/client')).compareApi),
  corpus: async () => asClientRecord((await import('@/features/corpus/api/client')).corpusVaultClient),
  'corpus-shape': async () => asClientRecord((await import('@/features/corpus-shape/api/client')).corpusShapeApi),
  download: async () => asClientRecord((await import('@/features/download/api/client')).downloadApi),
  explorer: async () => asClientRecord((await import('@/features/explorer/api/client')).explorerApi),
  files: async () => asClientRecord((await import('@/features/files/api/client')).filesApi),
  'git-review': async () => asClientRecord((await import('@/features/git-review/api/client')).gitReviewApi),
  health: async () => asClientRecord((await import('@/features/health/api/client')).healthApi),
  hub: async () => asClientRecord((await import('@/features/hub/api/client')).hubVaultClient),
  huggingface: async () => asClientRecord((await import('@/features/huggingface/api/client')).huggingfaceApi),
  jobs: async () => asClientRecord((await import('@/shared/jobs/client')).jobsApi),
  journal: async () => asClientRecord((await import('@/features/journal/api/client')).journalApi),
  learning: async () => asClientRecord((await import('@/features/learning/api/client')).learningApi),
  memory: async () => asClientRecord((await import('@/features/memory/api/client')).memoryVaultClient),
  mention: async () => asClientRecord((await import('@/features/mention/api/client')).mentionApi),
  model: async () => asClientRecord((await import('@/features/model/api/client')).modelApi),
  qa: async () => asClientRecord((await import('@/features/qa/api/client')).qaApi),
  reading: async () => asClientRecord((await import('@/features/reading/api/client')).readingApi),
  references: async () => asClientRecord((await import('@/features/references/api/client')).referencesApi),
  search: async () => asClientRecord((await import('@/features/search/api/client')).searchApi),
  settings: async () => asClientRecord((await import('@/features/settings/api/client')).settingsApi),
  speech: async () => asClientRecord((await import('@/features/speech/api/client')).speechApi),
  study: async () => asClientRecord((await import('@/features/study/api/client')).studyApi),
  transcription: async () => asClientRecord((await import('@/features/transcription/api/client')).transcriptionApi),
  updates: async () => asClientRecord((await import('@/features/updates/api/client')).updatesApi),
  vault: async () => asClientRecord((await import('@/features/vault/api/client')).vaultApi),
  web: async () => asClientRecord((await import('@/features/web/api/client')).webApi),
};
