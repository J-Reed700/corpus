import { createContext, useContext, type ReactNode } from 'react';

import type { SynthesisScope, WeekCandidateCounts } from '@/features/journal/components/SynthesizePopover';
import type { JournalEntrySummary } from '@/features/journal/hooks/useJournalEntries';
import type { DraftBlock } from '@/features/journal/hooks/useJournalNote';
import type { JournalSourceSummary } from '@/features/journal/hooks/useJournalSources';
import type { SnapshotMessage, WorkspaceNote } from '@/types/api/dailyNotes';

export interface JournalEditorNoteState {
  activeNote: WorkspaceNote | null;
  isLoadingNote: boolean;
  loadError: string | null;
  saveError: string | null;
  /** Set while the draft can never be saved over its page, and the user has to choose. */
  draftBlock: DraftBlock | null;
  hasPendingChanges: boolean;
  isSaving: boolean;
  onSaveNow: () => void;
  onDiscardDraft: () => void;
  onSaveDraftAsNewPage: () => void;
  onUpdateNoteContent: (content: string) => void;
}

export interface JournalEditorHighlightsState {
  pinnedHighlightIds: Set<string>;
  onAddHighlight: (text: string) => void;
  onRemoveHighlight: (highlightId: string) => void;
  onTogglePinnedHighlight: (highlightId: string) => void;
}

export interface JournalEditorPageState {
  journalName: string;
  /** Title of the page being edited, so the reader knows which one it is. */
  pageTitle: string | null;
  /** True when that title is just this journal's default page name. */
  isDefaultPage: boolean;
  /** A page that was just made: put the caret in its title. */
  autoFocusTitle?: boolean;
  onRenamePage: (title: string) => void;
  /** Opens another page of this journal. */
  onOpenPage: (noteId: string) => void;
}

export interface JournalEditorEntriesState {
  selectedEntry: JournalEntrySummary | null;
  selectedEntryMessages: SnapshotMessage[];
  selectedEntryLoading: boolean;
  pinnedEntryCount: number;
  deckCount: number;
  crossEntrySources: JournalSourceSummary[];
  crossEntryLoading: boolean;
  scannedConversationCount: number;
  onJumpToEntry: (entryId: string) => void;
  onSynthesize: (scope: SynthesisScope) => Promise<boolean>;
  weekCandidates?: WeekCandidateCounts;
}

export interface JournalEditorContextValue {
  note: JournalEditorNoteState;
  highlights: JournalEditorHighlightsState;
  page: JournalEditorPageState;
  entries: JournalEditorEntriesState;
  onNotify: (tone: 'info' | 'success' | 'error', message: string) => void;
  /** Monotonic signal incremented on explicit conversation picks to open the Context Inspector. */
  openContextRequest?: number;
}

const JournalEditorContext = createContext<JournalEditorContextValue | null>(null);

export function JournalEditorProvider({
  value,
  children,
}: {
  value: JournalEditorContextValue;
  children: ReactNode;
}) {
  return <JournalEditorContext.Provider value={value}>{children}</JournalEditorContext.Provider>;
}

export function useJournalEditorContext(): JournalEditorContextValue {
  const ctx = useContext(JournalEditorContext);
  if (ctx === null) {
    throw new Error('useJournalEditorContext must be used inside a JournalEditorProvider.');
  }
  return ctx;
}
