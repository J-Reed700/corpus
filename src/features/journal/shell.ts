/**
 * Lightweight shell & cross-feature surface for `@/features/journal`.
 *
 * Kept separate from `@/features/journal` (`JournalWorkspace`) so boot shell
 * hooks (`RootLayout`) and other features never pull `JournalWorkspace`,
 * Tiptap, or `framer-motion` into their bundles.
 */
export { createNoteSaveQueue } from './api/noteSaveQueue';
export {
  createJournal,
  JOURNALS_QUERY_KEY,
  useCapturedReferencesQuery,
  useJournalsQuery,
  WORKSPACE_NOTES_QUERY_KEY,
} from './api/queries';
export { rememberedJournalPageId } from './hooks/journalNoteStorage';
export { useQuickCapture } from './hooks/useQuickCapture';
export { useWeeklySynthesisCandidatesQuery } from './hooks/useWeeklySynthesisCandidatesQuery';
export {
  describeWeekCandidates,
  weekPageTitle,
  type WeekCandidateCounts,
} from './model/synthesisTargets';
export { useJournalSyntheses } from './synthesis/api';
export { runSynthesis } from './synthesis/runSynthesis';
export { useActiveSynthesis, useSynthesisPanel } from './synthesis/synthesisPanel';
