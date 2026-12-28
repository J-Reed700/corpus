/**
 * Reading surface: locating, highlighting, citations, and reader state.
 *
 * Heavy document viewers (`FilePreviewModal`, `MarkdownViewer`, `ReaderPane`)
 * live on `@/features/reading/viewers` so importing lightweight stores,
 * citations, or source adapters never drags `pdfjs-dist` or Tiptap into light
 * chunks.
 */

export {
  anchoredOccurrences,
  attachAnchoredOccurrences,
  CitationCard,
  citationCardProps,
  relationLabel,
  type AnchoredOccurrence,
} from './citations';
export { ArticleText } from './components/ArticleText';
export { CitationFootnote } from './components/CitationFootnote';
export { CitationHoverCard, type CitationHover } from './components/CitationHoverCard';
export { CitationSourcesRow } from './components/CitationSourcesRow';
export { CitationVisibilityToggle } from './components/CitationVisibilityToggle';
export { PassageHighlighter, type PassageHighlighterProps } from './components/PassageHighlighter';
export { SelectionToolbar, type SelectionToolbarProps } from './components/SelectionToolbar';
export { SentenceHoverCard, type ClaimHover } from './components/SentenceHoverCard';
export { SourceCitations } from './components/SourceCitations';
export { useCitationInteractions } from './hooks/useCitationInteractions';
export {
  useDockedSplitLayout,
  type DockedSplitLayout,
  type UseDockedSplitLayoutOptions,
} from './hooks/useDockedSplitLayout';
export {
  useDeletePassageReferenceMutation,
  usePassageReferenceIds,
  usePassageReferencesQuery,
  useUpdatePassageReferenceMutation,
} from './hooks/usePassageReferencesQuery';
export { useReaderClosesWithOwner } from './hooks/useReaderClosesWithOwner';
export { useReaderRoom } from './hooks/useReaderRoom';
export { useTextSelection, type TextSelectionState } from './hooks/useTextSelection';
export {
  approximateScrollRatio,
  buildNeedles,
  formatSourceLocation,
  isTimestampSection,
  locatorFromSource,
  normalizeForMatch,
  recallLocation,
  rememberLocation,
  timestampSectionStartSeconds,
} from '@/shared/sources/passageLocator';
export { articleBlocks } from './model/articleBlocks';
export { blocksWithin, visibleText } from './model/inlineMarkdown';
export {
  buildPassageTextRenderer,
  escapeHtml,
  findPassagePage,
} from './model/pdfPassageSearch';
export {
  fromConversationLinkedDocument,
  fromConversationWebSource,
  fromCorpusEntry,
  fromDocumentMetadata,
  fromFilePath,
  fromJournalSource,
  fromLearningEvidencePassage,
  fromLearningSource,
  fromLearningSourceVersion,
  fromRecentDocument,
  fromSearchResult,
  fromStudySource,
  learningPassageUrl,
  type JournalSourceInput,
  type ResolvedReaderTarget,
  type WebSourceInput,
} from './model/sourceAdapter';
export { useCitationDisplayStore } from './stores/citationDisplayStore';
export {
  READER_MAX_WIDTH,
  READER_MIN_CHAT_WIDTH,
  READER_MIN_WIDTH,
  useReaderStore,
} from './stores/readerStore';
