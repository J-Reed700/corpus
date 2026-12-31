import { useCallback, useEffect, useMemo, useState } from 'react';

import { useExplorerIndexCommands } from '@/features/explorer';
import { registerEditorFlush } from '@/features/file-edit';
import type * as Wire from '@/lib/bindings';
import { toast } from '@/stores/toastStore';

import { useRepositoryFilter } from './useRepositoryFilter';
import { useReviewEvents } from '../api/events';
import { useRefreshReview, useReview, useReviewFiles, useStatsRefresh } from '../api/queries';
import { reviewLensOf, reviewSourceKindOf, type DomainComparisonSpecDto, type ReviewSourceKindDto } from '../api/reviewTypes';
import { isGitSource } from '../model/contentKind';
import { EMPTY_FILTER, type Filter } from '../model/filter';
import { useDiscussionViewStore } from '../stores/discussionViewStore';
import { flushColumnEdits, useEditViewStore } from '../stores/editViewStore';
import { useReviewViewStore } from '../stores/reviewViewStore';

/**
 * Owns an open review's backend queries, active filter & preset memory,
 * refresh/recheck mutations, live event subscriptions, and session lifecycle
 * resets.
 */
export function useReviewWorkspaceData(reviewId: string) {
  const review = useReview(reviewId);
  const refresh = useRefreshReview();
  const reviewComparison = review.data ? (review.data.comparison as DomainComparisonSpecDto) : undefined;
  const reviewSourceKind =
    review.data && reviewComparison
      ? reviewSourceKindOf({
          sourceKind: (review.data as { sourceKind?: ReviewSourceKindDto }).sourceKind,
          comparison: reviewComparison,
        })
      : undefined;
  const reviewLens = review.data ? reviewLensOf(review.data as { lens?: ReturnType<typeof reviewLensOf> }) : undefined;
  // Repository settings & presets apply to Git repositories only; non-git folders skip them and start with EMPTY_FILTER.
  const repoSettingsRoot =
    review.data === undefined ? undefined : reviewSourceKind && isGitSource(reviewSourceKind) ? review.data.root : null;
  const { starting, remember } = useRepositoryFilter(repoSettingsRoot);

  /** What a person set the filter to. It lives here, not in the URL, and starts afresh for each review. */
  const [edited, setEdited] = useState<Filter | null>(null);
  const filter = edited ?? starting;
  const snapshotId = review.data?.snapshot.id ?? null;
  const files = useReviewFiles(reviewId, filter ? snapshotId : null, filter ?? EMPTY_FILTER);
  // While a new round's files are read, the last round's list is still held; its columns are not this round's.
  const list = files.data?.snapshotId === snapshotId ? files.data : undefined;
  const shown = useMemo(() => list?.files ?? [], [list]);
  const shownPaths = useMemo(() => new Set(shown.map((file) => file.path)), [shown]);

  const resetSession = useReviewViewStore((state) => state.resetSession);
  const setSelection = useReviewViewStore((state) => state.setSelection);
  const resetDiscussions = useDiscussionViewStore((state) => state.resetSession);
  const { mutate: refreshReview, mutateAsync: readRoundAgain, isPending: refreshing } = refresh;

  useStatsRefresh(reviewId, snapshotId, review.data?.statsComplete);
  useReviewEvents(reviewId);

  const root = review.data?.root ?? null;
  const index = useExplorerIndexCommands();
  useEffect(() => {
    if (!root) return;
    let current = true;
    void index.open(root, () => current);
    return () => {
      current = false;
    };
  }, [index, root]);

  const reviewRefetchError = review.isRefetchError ? review.error : null;
  const filesRefetchError = files.isRefetchError ? files.error : null;
  useEffect(() => {
    if (reviewRefetchError) {
      toast.error("Couldn't check the review for changes", { message: reviewRefetchError.message });
    }
  }, [reviewRefetchError]);
  useEffect(() => {
    if (filesRefetchError) {
      toast.error("Couldn't update the list of changes", { message: filesRefetchError.message });
    }
  }, [filesRefetchError]);

  useEffect(() => {
    resetSession();
    return resetSession;
  }, [resetSession, reviewId]);
  useEffect(() => {
    resetDiscussions();
    return resetDiscussions;
  }, [resetDiscussions, reviewId]);
  useEffect(() => setSelection(null), [setSelection, snapshotId]);
  useEffect(() => registerEditorFlush(flushColumnEdits), []);

  const refreshNow = useCallback(
    () =>
      refreshReview(
        { reviewId },
        {
          onSuccess: () => useEditViewStore.getState().clearSaved(),
          onError: (error) => toast.error("Couldn't refresh the review", { message: error.message }),
        },
      ),
    [refreshReview, reviewId],
  );
  const refreshAndWait = useCallback(
    () => readRoundAgain({ reviewId }).then(() => useEditViewStore.getState().clearSaved()),
    [readRoundAgain, reviewId],
  );
  const { refetch: readReviewAgain } = review;
  const recheck = useCallback(() => readReviewAgain().then((read) => read.data), [readReviewAgain]);

  const clearActiveFilter = useCallback(() => setEdited(EMPTY_FILTER), []);
  const applyPreset = useCallback(
    (preset: Wire.PresetDto) => {
      setEdited(preset.filter);
      remember(preset);
    },
    [remember],
  );

  return {
    review,
    reviewComparison,
    reviewLens,
    root,
    snapshotId,
    files,
    list,
    shown,
    shownPaths,
    filter,
    setEdited,
    applyPreset,
    clearActiveFilter,
    refreshing,
    refreshNow,
    refreshAndWait,
    recheck,
  };
}
