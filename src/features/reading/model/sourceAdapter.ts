/**
 * Single canonical source-of-truth adapter: turns every source or document
 * representation across Sourcework into a `SourceWithMetadata` + optional
 * `PassageLocator` for `SourceReaderBody` / `FilePreviewModal` / `ReaderPane`.
 *
 * Domain-specific adapters live under `./adapters/` and are re-exported here
 * so every surface speaks through one canonical surface.
 */

export {
  fromConversationLinkedDocument,
  fromConversationWebSource,
  fromJournalSource,
  fromStudySource,
  type JournalSourceInput,
  type WebSourceInput,
} from './adapters/conversationAdapters';
export {
  fromLearningEvidencePassage,
  fromLearningSource,
  fromLearningSourceVersion,
  learningPassageUrl,
  type LearningSourceVersionReading,
} from './adapters/learningAdapters';
export {
  fromCorpusEntry,
  fromDocumentMetadata,
  fromFilePath,
  fromRecentDocument,
  fromSearchResult,
} from './adapters/libraryAdapters';
export {
  resolveVaultDocumentId,
  type ResolvedReaderTarget,
} from './adapters/shared';
