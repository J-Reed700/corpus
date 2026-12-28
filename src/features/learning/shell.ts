/**
 * Lightweight shell & cross-feature surface for `@/features/learning`.
 *
 * Kept separate from `@/features/learning` (`LearningStudioPage`) so `App.tsx`,
 * `settings`, `chat`, and `dashboard` never pull Studio's heavy canvas or code
 * editor chunks into their bundles.
 */
export { useCourseTurnEndListener } from './api/useCourseTurnEndListener';
export { accuracyLine } from './lessons/review/CheckerAccuracy';
export {
  useFlashcardDecks,
  useGenerateConversationFlashcardDeck,
} from './recall/flashcards/useFlashcards';
export {
  kindWord,
  LEVEL_WORD,
  overrideLines,
} from './sources/trust/trustPresentation';
export {
  useCheckerReliability,
  useClearSourceTrustOverride,
  useExportProvenanceEval,
  useSourceTrustCalibration,
  useSourceTrustOverrides,
} from './sources/trust/useSourceTrust';
export { useLearningPrograms } from './workspace/useLearningStudio';
