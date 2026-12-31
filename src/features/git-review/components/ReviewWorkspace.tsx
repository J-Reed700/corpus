import { useCallback, useState } from 'react';

import { SectionLoading } from '@/components/LoadingState';
import { useRequestedTangentHost, useRequestedThread } from '@/features/chat';
import { useCodeTangentSurface } from '@/features/code-tangents';
import { ReaderPane } from '@/features/reading/viewers';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';

import { useLinkedReview } from './forge/ForgeReviewContext';
import { SubmitReviewHost } from './forge/SubmitReviewHost';
import { ReviewCanvasBody } from './ReviewCanvasBody';
import { ReviewChatDock } from './ReviewChatDock';
import { ReviewFooter } from './ReviewFooter';
import { ReviewLeaveGuard } from './ReviewLeaveGuard';
import { ReviewToolbar } from './ReviewToolbar';
import { ReviewUnavailable } from './ReviewUnavailable';
import { StaleBanner } from './StaleBanner';
import { useEditMode } from '../hooks/useEditMode';
import { useOpenAtFile } from '../hooks/useOpenAtFile';
import { useReviewCanvasNavigation } from '../hooks/useReviewCanvasNavigation';
import { useReviewChat } from '../hooks/useReviewChat';
import { ReviewChatActionsContext } from '../hooks/useReviewChatActions';
import { useReviewKeyboardActions } from '../hooks/useReviewKeyboardActions';
import { useReviewThread } from '../hooks/useReviewThread';
import { useReviewThreadHost } from '../hooks/useReviewThreadHost';
import { useReviewWorkspaceData } from '../hooks/useReviewWorkspaceData';
import { EMPTY_FILTER } from '../model/filter';
import { REVIEW_START_PATH } from '../model/paths';
import { useEditViewStore } from '../stores/editViewStore';
import { useReviewViewStore } from '../stores/reviewViewStore';

import type { FilterEditRequest } from './FilterBar';

/** One open review: its toolbar, its file list and the column strip. Remounts, and so starts afresh, for another review. */
export function ReviewWorkspace({ reviewId }: { reviewId: string }) {
  const navigate = useAppNavigate();
  const [filterRequest, setFilterRequest] = useState<FilterEditRequest | null>(null);
  const clearFilterRequest = useCallback(() => setFilterRequest(null), []);

  const {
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
  } = useReviewWorkspaceData(reviewId);

  const cycleToolbar = useReviewViewStore((state) => state.cycleToolbar);
  const toggleDiffMode = useReviewViewStore((state) => state.toggleDiffMode);
  const toggleWrap = useReviewViewStore((state) => state.toggleWrap);
  const codePx = useReviewViewStore((state) => state.codePx);
  const stepCode = useReviewViewStore((state) => state.stepCode);
  const chatOpen = useReviewViewStore((state) => state.chatOpen);
  const setChatOpen = useReviewViewStore((state) => state.setChatOpen);
  const chatSide = useReviewViewStore((state) => state.chatSide);
  const setChatWidth = useReviewViewStore((state) => state.setChatWidth);
  const toggleChat = useReviewViewStore((state) => state.toggleChat);
  const swapChatSide = useReviewViewStore((state) => state.swapChatSide);
  const editSaved = useEditViewStore((state) => state.saved.length > 0);

  const edit = useEditMode({ review: review.data, refresh: refreshAndWait, recheck });
  const nav = useReviewCanvasNavigation({ list, editing: edit.editing });

  const threads = useReviewThread({
    reviewId,
    root,
    title: review.data?.title ?? null,
    autoCreate: chatOpen && review.data !== undefined,
  });
  const { actions: chatActions, focusRequest } = useReviewChat({
    review: review.data,
    filter: filter ?? EMPTY_FILTER,
    threads,
  });
  useCodeTangentSurface(root === null ? null : { root, reviewId, threadId: threads.ensureActive });

  const openChat = useCallback(() => setChatOpen(true), [setChatOpen]);
  useRequestedTangentHost({ threads, onOpenChat: openChat });
  useRequestedThread({
    scope: reviewId,
    threads: threads.threads,
    loaded: !threads.preparing && !threads.error,
    refreshing: threads.refreshing,
    select: threads.select,
    onOpenChat: openChat,
  });

  useReviewThreadHost({
    reviewId,
    root,
    snapshotId,
    headKind: review.data?.snapshot.headKind ?? null,
    filter: filter ?? null,
    shownPaths,
    strip: nav.revealing,
    onReference: nav.openReference,
  });

  const stale = review.data?.staleness.stale === true;
  const linked = (review.data?.changeRequest ?? null) !== null;
  const changeRequestUrl = useLinkedReview()?.changeRequest?.webUrl ?? null;

  useOpenAtFile({
    ready: list !== undefined,
    readsDisk: review.data !== undefined && review.data.snapshot.headKind !== 'commit',
    stale,
    refreshing,
    refresh: refreshNow,
    files: shown,
    hiddenCount: list ? Math.max(0, list.total - shown.length) : 0,
    onClearFilter: clearActiveFilter,
    strip: nav.stripRef,
  });

  useReviewKeyboardActions({
    enabled: review.data !== undefined,
    reviewId,
    reviewComparison,
    shown,
    stripRef: nav.stripRef,
    linked,
    stale,
    refreshing,
    cycleToolbar,
    toggleDiffMode,
    toggleWrap,
    toggleEdit: edit.toggle,
    toggleChat,
    swapChatSide,
    toggleOverview: nav.toggleOverview,
    refreshNow,
    stepCode,
    zoomBy: nav.zoomBy,
    zoomTo: nav.zoomTo,
    onRequestFilterPath: setFilterRequest,
  });

  const leaveReview = useCallback(() => navigate(REVIEW_START_PATH), [navigate]);
  const { reviewWithAi: runReviewWithAi } = chatActions;
  const reviewWithAi = useCallback(() => void runReviewWithAi(), [runReviewWithAi]);

  if (review.isPending) return <SectionLoading message="Opening the review…" />;
  if (review.isLoadingError) {
    return (
      <ReviewUnavailable
        reviewId={reviewId}
        message={review.error.message}
        onLeave={leaveReview}
      />
    );
  }

  const { readerAvailableWidth, chatMin, chatMax, chatPx } = nav.splitLayout;
  const chatColumn = chatOpen && (
    <ReviewChatDock
      reviewId={reviewId}
      threads={threads}
      focusRequest={focusRequest}
      comparison={reviewComparison}
      lens={reviewLens}
      chatSide={chatSide}
      wideChat={nav.wideChat}
      chatPx={chatPx}
      chatMin={chatMin}
      chatMax={chatMax}
      onResize={setChatWidth}
      onReset={nav.resetChatWidth}
      onToggleExpand={nav.toggleChatExpanded}
    />
  );

  return (
    <ReviewChatActionsContext.Provider value={chatActions}>
      <div className="relative flex h-full min-h-0 min-w-0 flex-1 flex-col bg-bg">
        <h1 className="sr-only">{review.data.title}</h1>
        <ReviewToolbar
          review={review.data}
          list={list}
          filter={filter ?? EMPTY_FILTER}
          onFilterChange={setEdited}
          onPresetApply={applyPreset}
          filterRequest={filterRequest}
          onFilterRequestHandled={clearFilterRequest}
          refreshing={refreshing}
          onRefresh={refreshNow}
          onDeleted={leaveReview}
          fileListShown={nav.fileListInView}
          onToggleFileList={nav.toggleFileList}
          chatOpen={chatOpen}
          onToggleChat={toggleChat}
          onReviewWithAi={reviewWithAi}
          reviewWithAiBusy={chatActions.busy}
          editing={edit.editing}
          onToggleEdit={edit.toggle}
          editBlocked={edit.entering ? 'Reading the round again before Edit starts' : edit.blocked}
          editDirty={edit.dirty}
        />
        <StaleBanner
          review={review.data}
          onRefresh={refreshNow}
          refreshing={refreshing}
          note={edit.editing && editSaved ? 'Your saved edits join the review when you leave Edit or refresh.' : undefined}
        />
        <div ref={nav.setRow} className="flex min-h-0 flex-1">
          {chatSide === 'left' && chatColumn}
          <ReviewCanvasBody
            review={review.data}
            files={{
              list,
              shown,
              error: files.isError ? files.error : null,
              onClearFilter: clearActiveFilter,
            }}
            layout={{
              wideChat: nav.wideChat,
              fileListShown: nav.fileListShown,
              columnKeep: nav.columnKeep,
              changeRequestUrl,
            }}
            reference={{
              active: nav.reference,
              onClose: nav.closeReference,
            }}
            refs={{
              stripRef: nav.stripRef,
              overviewRef: nav.overviewRef,
              onBodyElement: nav.setBodyEl,
            }}
            actions={{
              onOpenFromMap: nav.openFromMap,
              onSelectRailFile: nav.selectRailFile,
              onScrubRailFile: nav.scrubRailFile,
              onAskChat: chatActions.askChat,
            }}
          />
          {chatSide === 'right' && chatColumn}
          <ReaderPane
            rowWidth={nav.rowWidth}
            availableWidth={readerAvailableWidth}
            resetKey={`${reviewId}:${threads.activeId ?? ''}`}
            onFocusChange={nav.setReaderFocused}
          />
        </div>
        <ReviewFooter
          review={review.data}
          files={shown}
          zoom={nav.zoom}
          onZoom={nav.setZoomLevel}
          codePx={codePx}
          onCodeSize={stepCode}
        />
        <SubmitReviewHost review={review.data} />
        {root !== null && <ReviewLeaveGuard reviewId={reviewId} root={root} />}
      </div>
    </ReviewChatActionsContext.Provider>
  );
}
