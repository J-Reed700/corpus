import { createContext, useContext, type ReactNode } from 'react';

import type * as Wire from '@/lib/bindings';

import type { ColumnChoices, DiffViewHandle } from './columnTypes';
import type { DiffViewMemory } from './diffViewBuilder';
import type { SelectionAction } from '../model/selectionActions';
import type { RoundRevisions } from '../model/tangents';
import type { DiffMode, LineSelection } from '../stores/reviewViewStore';

/**
 * Strip-wide review configuration, display settings, and stable action
 * callbacks shared by every `ColumnStripSlot`, `FileColumn`, `FileColumnHeader`,
 * `FileColumnBody`, and `DiffView` inside a `ColumnStrip`.
 */
export interface ReviewColumnContextValue {
  reviewId: string;
  snapshotId: string;
  /** The repository's folder, for opening it in Explorer and for the tangents asked about its files. */
  root: string | null;
  /** The round's two commits: the version of a file a tangent is about. */
  round: RoundRevisions;
  /** Focus reads the file whole, with its runs of unchanged lines open. */
  openUnchanged: boolean;
  mode: DiffMode;
  wrap: boolean;
  options: Wire.DiffOptionsDto;
  /** The strip is at rest, so columns may read their diffs; while it moves, passed columns do not. */
  load: boolean;
  /** The latest round's number, when files can be compared with an earlier round of the review. */
  latestRound?: number;
  /** One of the actions on the picked lines was chosen from the bar that floats against them. */
  onAction?: (action: SelectionAction) => void;
  onSelect: (selection: LineSelection | null) => void;
  onMemory?: (choiceKey: string, memory: DiffViewMemory) => void;
  onChoices?: (choiceKey: string, next: ColumnChoices) => void;
  onToggleViewed: (file: Wire.FileChangeDto, index: number) => void;
  onToggleCollapse: (file: Wire.FileChangeDto) => void;
  /** The width while the edge is dragged, and once more with `commit` when it is let go. */
  onResize: (path: string, px: number, commit: boolean) => void;
  /** The reader worked in this column. */
  onFocus: (path: string) => void;
  onDiffHandle?: (path: string, diff: DiffViewHandle | null) => void;
}

const ReviewColumnContext = createContext<ReviewColumnContextValue | null>(null);

export function ReviewColumnProvider({
  value,
  children,
}: {
  value: ReviewColumnContextValue;
  children: ReactNode;
}) {
  return <ReviewColumnContext.Provider value={value}>{children}</ReviewColumnContext.Provider>;
}

export function useReviewColumnContext(): ReviewColumnContextValue {
  const ctx = useContext(ReviewColumnContext);
  if (ctx === null) {
    throw new Error('useReviewColumnContext must be used inside a ReviewColumnProvider.');
  }
  return ctx;
}

export function useOptionalReviewColumnContext(): ReviewColumnContextValue | null {
  return useContext(ReviewColumnContext);
}
