import { useMemo, type RefObject } from 'react';

import type * as Wire from '@/lib/bindings';

import { useReviewKeys } from './useReviewKeys';
import { useReviewShortcutSheet } from './useReviewShortcutSheet';
import { defaultViewModeFor, isSingleDocumentReview } from '../model/contentKind';
import { useForgePublishStore } from '../stores/forgePublishStore';
import { useReviewViewStore, type ColumnViewMode } from '../stores/reviewViewStore';

import type { DomainComparisonSpecDto } from '../api/reviewTypes';
import type { ColumnStripHandle } from '../components/columnTypes';
import type { FilterEditRequest } from '../components/FilterBar';
import type { ReviewActionHandlers } from '../model/keymap';
import type { ZoomLevel } from '../model/zoom';

export interface UseReviewKeyboardActionsOptions {
  enabled: boolean;
  reviewId: string;
  reviewComparison: DomainComparisonSpecDto | undefined;
  shown: readonly Wire.FileChangeDto[];
  stripRef: RefObject<ColumnStripHandle | null>;
  linked: boolean;
  stale: boolean;
  refreshing: boolean;
  cycleToolbar: () => void;
  toggleDiffMode: (reviewId?: string, currentMode?: ColumnViewMode) => void;
  toggleWrap: () => void;
  toggleEdit: () => void;
  toggleChat: () => void;
  swapChatSide: () => void;
  toggleOverview: () => void;
  refreshNow: () => void;
  stepCode: (delta: -1 | 0 | 1) => void;
  zoomBy: (direction: 1 | -1, path?: string | null) => void;
  zoomTo: (next: ZoomLevel, path?: string | null) => void;
  onRequestFilterPath: (request: FilterEditRequest) => void;
}

/** Wires Review's keyboard shortcut handlers and shortcut help sheet. */
export function useReviewKeyboardActions({
  enabled,
  reviewId,
  reviewComparison,
  shown,
  stripRef,
  linked,
  stale,
  refreshing,
  cycleToolbar,
  toggleDiffMode,
  toggleWrap,
  toggleEdit,
  toggleChat,
  swapChatSide,
  toggleOverview,
  refreshNow,
  stepCode,
  zoomBy,
  zoomTo,
  onRequestFilterPath,
}: UseReviewKeyboardActionsOptions): void {
  const handlers = useMemo<ReviewActionHandlers>(
    () => ({
      // Keys for a linked change request: a review of local changes has neither an Overview nor a review to submit.
      ...(linked
        ? {
            overview: toggleOverview,
            submitReview: () => useForgePublishStore.getState().setSubmitOpen(true),
          }
        : {}),
      cycleToolbar,
      toggleDiffMode: () => {
        const state = useReviewViewStore.getState();
        if (reviewComparison && isSingleDocumentReview(reviewComparison)) {
          const active = state.reviewModes[reviewId] === 'unified' ? 'unified' : 'document';
          state.setReviewMode(reviewId, active === 'unified' ? 'document' : 'unified');
          return;
        }
        const activePath = state.focusedPath ?? shown[0]?.path ?? null;
        const currentMode =
          state.reviewModes[reviewId] ??
          (reviewComparison && activePath
            ? defaultViewModeFor({
                comparison: reviewComparison,
                path: activePath,
                storedDiffMode: state.diffMode,
              })
            : state.diffMode);
        toggleDiffMode(reviewId, currentMode);
      },
      toggleWrap,
      toggleEdit,
      filterPath: () => {
        // The path filter lives on the toolbar's second row.
        useReviewViewStore.setState({ toolbar: 'full' });
        onRequestFilterPath({ kind: 'pathText' });
      },
      // The key refreshes when the review says it is stale (design §12.8); the toolbar's button can be pressed any time.
      refresh: () => {
        if (stale && !refreshing) refreshNow();
      },
      toggleChat,
      swapChatSide,
      // Handling the change (design §12.12): how close the reader is, and how large the code is.
      zoomIn: () => zoomBy(1),
      zoomOut: () => zoomBy(-1),
      zoomReset: () => zoomTo('strip'),
      toggleMap: () => zoomTo(useReviewViewStore.getState().zoom === 'map' ? 'strip' : 'map'),
      textLarger: () => stepCode(1),
      textSmaller: () => stepCode(-1),
      textReset: () => stepCode(0),
    }),
    [
      cycleToolbar,
      linked,
      onRequestFilterPath,
      refreshNow,
      refreshing,
      reviewComparison,
      reviewId,
      shown,
      stale,
      stepCode,
      swapChatSide,
      toggleChat,
      toggleDiffMode,
      toggleEdit,
      toggleOverview,
      toggleWrap,
      zoomBy,
      zoomTo,
    ],
  );

  useReviewKeys({ enabled, stripRef, handlers });
  useReviewShortcutSheet();
}
