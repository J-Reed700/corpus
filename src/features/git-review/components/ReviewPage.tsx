import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { useSearchParams } from 'react-router';

import { SectionLoading } from '@/components/LoadingState';
import { useRequestedTangentHost, useRequestedThread } from '@/features/chat';
import { useCodeTangentSurface } from '@/features/code-tangents';
import { useExplorerIndexCommands } from '@/features/explorer';
import { registerEditorFlush } from '@/features/file-edit';
import { useDockedSplitLayout } from '@/features/reading';
import { ReaderPane } from '@/features/reading/viewers';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import type * as Wire from '@/lib/bindings';
import { toast } from '@/stores/toastStore';

import { createColumnKeep } from './columnKeep';
import { FlipIn } from './FlipIn';
import { ForgeHostsDialog } from './forge/ForgeHostsDialog';
import { ForgeReviewProvider, useLinkedReview } from './forge/ForgeReviewContext';
import { SubmitReviewHost } from './forge/SubmitReviewHost';
import { ReviewCanvasBody } from './ReviewCanvasBody';
import { ReviewChatDock } from './ReviewChatDock';
import { ReviewFooter } from './ReviewFooter';
import { ReviewLeaveGuard } from './ReviewLeaveGuard';
import { ReviewStart } from './ReviewStart';
import { ReviewToolbar } from './ReviewToolbar';
import { ReviewUnavailable } from './ReviewUnavailable';
import { StaleBanner } from './StaleBanner';
import { useReviewEvents } from '../api/events';
import { useRefreshReview, useReview, useReviewFiles, useStatsRefresh } from '../api/queries';
import { reviewLensOf, reviewSourceKindOf, type DomainComparisonSpecDto, type ReviewSourceKindDto } from '../api/reviewTypes';
import { useEditMode } from '../hooks/useEditMode';
import { useElementWidth } from '../hooks/useElementWidth';
import { useOpenAtFile } from '../hooks/useOpenAtFile';
import { usePasteChangeRequest } from '../hooks/usePasteChangeRequest';
import { usePinchZoom } from '../hooks/usePinchZoom';
import { useRepositoryFilter } from '../hooks/useRepositoryFilter';
import { useReviewChat } from '../hooks/useReviewChat';
import { ReviewChatActionsContext } from '../hooks/useReviewChatActions';
import { useReviewKeyboardActions } from '../hooks/useReviewKeyboardActions';
import { useReviewPaletteCommands } from '../hooks/useReviewPaletteCommands';
import { useReviewThread } from '../hooks/useReviewThread';
import { useReviewThreadHost } from '../hooks/useReviewThreadHost';
import { useZoomFlip } from '../hooks/useZoomFlip';
import { isGitSource } from '../model/contentKind';
import { EMPTY_FILTER, type Filter } from '../model/filter';
import { REVIEW_START_PATH } from '../model/paths';
import { stepZoom, type ZoomLevel } from '../model/zoom';
import { useDiscussionViewStore } from '../stores/discussionViewStore';
import { flushColumnEdits, useEditViewStore } from '../stores/editViewStore';
import { useForgeViewStore } from '../stores/forgeViewStore';
import { DEFAULT_CHAT_PX, MAX_CHAT_PX, MIN_CHAT_PX, useReviewViewStore } from '../stores/reviewViewStore';

import type { ColumnStripHandle } from './ColumnStrip';
import type { FilterEditRequest } from './FilterBar';
import type { ReferenceRequest } from '../model/reference';

import './review.css';
import './zoom.css';

/** With no file list beside them, the columns keep at least this much of the row, whatever the chat is dragged to. */
const STRIP_MIN_PX = 480;
/** The file list's own width, as `FileRail` draws it. */
const FILE_RAIL_PX = 232;
/** With the file list and the chat both open, a strip narrower than this shows no readable line of a diff. */
const STRIP_READABLE_PX = 280;

/** One open review: its toolbar, its file list and the column strip. Remounts, and so starts afresh, for another review. */
function ReviewWorkspace({ reviewId }: { reviewId: string }) {
  const navigate = useAppNavigate();
  const stripRef = useRef<ColumnStripHandle>(null);
  /** The linked change request's column, and the columns' own place: `o` goes to one and back to the other. */
  const overviewRef = useRef<HTMLElement>(null);
  /** The strip's own place, for `o` to return to and for the pinch to be heard on. */
  const [bodyEl, setBodyEl] = useState<HTMLDivElement | null>(null);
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
  const [filterRequest, setFilterRequest] = useState<FilterEditRequest | null>(null);
  const clearFilterRequest = useCallback(() => setFilterRequest(null), []);
  const snapshotId = review.data?.snapshot.id ?? null;
  const files = useReviewFiles(reviewId, filter ? snapshotId : null, filter ?? EMPTY_FILTER);
  // While a new round's files are read, the last round's list is still held; its columns are not this round's.
  const list = files.data?.snapshotId === snapshotId ? files.data : undefined;
  const shown = useMemo(() => list?.files ?? [], [list]);
  const shownPaths = useMemo(() => new Set(shown.map((file) => file.path)), [shown]);
  const focusedPath = useReviewViewStore((state) => state.focusedPath);
  const setFocusedPath = useReviewViewStore((state) => state.setFocusedPath);
  const fileRailOpen = useReviewViewStore((state) => state.fileRailOpen);
  const toggleFileRail = useReviewViewStore((state) => state.toggleFileRail);
  const resetSession = useReviewViewStore((state) => state.resetSession);
  const setSelection = useReviewViewStore((state) => state.setSelection);
  const cycleToolbar = useReviewViewStore((state) => state.cycleToolbar);
  const toggleDiffMode = useReviewViewStore((state) => state.toggleDiffMode);
  const toggleWrap = useReviewViewStore((state) => state.toggleWrap);
  const zoom = useReviewViewStore((state) => state.zoom);
  const codePx = useReviewViewStore((state) => state.codePx);
  const stepCode = useReviewViewStore((state) => state.stepCode);
  const chatOpen = useReviewViewStore((state) => state.chatOpen);
  const setChatOpen = useReviewViewStore((state) => state.setChatOpen);
  const chatSide = useReviewViewStore((state) => state.chatSide);
  const chatWidth = useReviewViewStore((state) => state.chatWidth);
  const setChatWidth = useReviewViewStore((state) => state.setChatWidth);
  const toggleChat = useReviewViewStore((state) => state.toggleChat);
  const swapChatSide = useReviewViewStore((state) => state.swapChatSide);
  const [chatExpanded, setChatExpanded] = useState(false);
  const wideChat = chatOpen && chatExpanded;
  const wideChatRef = useRef(wideChat);
  wideChatRef.current = wideChat;
  const toggleChatExpanded = useCallback(() => setChatExpanded((value) => !value), []);
  useEffect(() => {
    if (!chatOpen) setChatExpanded(false);
  }, [chatOpen]);
  const { mutate: refreshReview, mutateAsync: readRoundAgain, isPending: refreshing } = refresh;
  const editSaved = useEditViewStore((state) => state.saved.length > 0);
  useStatsRefresh(reviewId, snapshotId, review.data?.statsComplete);
  useReviewEvents(reviewId);

  const root = review.data?.root ?? null;
  const threads = useReviewThread({
    reviewId,
    root,
    title: review.data?.title ?? null,
    autoCreate: chatOpen && review.data !== undefined,
  });
  const { actions: chatActions, focusRequest } = useReviewChat({ review: review.data, filter: filter ?? EMPTY_FILTER, threads });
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
  const changeRequestUrl = useLinkedReview()?.changeRequest?.webUrl ?? null;
  const [reference, setReference] = useState<ReferenceRequest | null>(null);
  const { capture } = useZoomFlip(zoom);
  const zoomTo = useCallback(
    (next: ZoomLevel, path: string | null = null) => {
      const view = useReviewViewStore.getState();
      if (next === view.zoom) return;
      const target = path ?? view.focusedPath;
      capture(target);
      if (target !== null) view.setFocusedPath(target);
      view.setZoom(next);
    },
    [capture],
  );
  const zoomBy = useCallback(
    (direction: 1 | -1, path: string | null = null) => zoomTo(stepZoom(useReviewViewStore.getState().zoom, direction), path),
    [zoomTo],
  );
  usePinchZoom(bodyEl, zoomBy);

  const waitingReveal = useRef<Parameters<ColumnStripHandle['revealLines']> | null>(null);
  const waitingScroll = useRef<string | null>(null);
  const revealing = useRef({
    scrollToPath: (path: string) => {
      if (wideChatRef.current) {
        waitingScroll.current = path;
        setChatExpanded(false);
        if (!stripRef.current) zoomTo('strip', path);
        return;
      }
      if (stripRef.current) stripRef.current.scrollToPath(path);
      else zoomTo('strip', path);
    },
    revealLines: (path: string, side: 'base' | 'head', startLine: number, lineCount: number) => {
      if (wideChatRef.current) {
        waitingReveal.current = [path, side, startLine, lineCount];
        setChatExpanded(false);
        if (!stripRef.current) zoomTo('strip', path);
        return;
      }
      if (stripRef.current) {
        stripRef.current.revealLines(path, side, startLine, lineCount);
        return;
      }
      waitingReveal.current = [path, side, startLine, lineCount];
      zoomTo('strip', path);
    },
  });
  useLayoutEffect(() => {
    if (wideChat || stripRef.current === null) return;
    const waiting = waitingReveal.current;
    if (waiting !== null) {
      waitingReveal.current = null;
      waitingScroll.current = null;
      stripRef.current.revealLines(...waiting);
      return;
    }
    const scrollPath = waitingScroll.current;
    if (scrollPath !== null) {
      waitingScroll.current = null;
      stripRef.current.scrollToPath(scrollPath);
    }
  }, [wideChat, zoom, list]);

  const [columnKeep] = useState(createColumnKeep);
  const referenceCount = useRef(0);
  const openReference = useCallback((request: Omit<ReferenceRequest, 'nonce'>) => {
    setChatExpanded(false);
    referenceCount.current += 1;
    setReference({ ...request, nonce: referenceCount.current });
  }, []);
  useReviewThreadHost({
    reviewId,
    root,
    snapshotId,
    headKind: review.data?.snapshot.headKind ?? null,
    filter: filter ?? null,
    shownPaths,
    strip: revealing,
    onReference: openReference,
  });

  const [row, setRow] = useState<HTMLDivElement | null>(null);
  const rowWidth = useElementWidth(row);
  const crowded = Boolean(rowWidth) && chatOpen && rowWidth < FILE_RAIL_PX + MIN_CHAT_PX + STRIP_READABLE_PX;
  const fileListShown = fileRailOpen && !crowded;
  const fileListInView = fileListShown && !wideChat;
  const toggleFileList = useCallback(() => {
    if (fileListInView) {
      toggleFileRail();
      return;
    }
    setChatExpanded(false);
    if (crowded) setChatOpen(false);
    if (!fileRailOpen) toggleFileRail();
  }, [crowded, fileListInView, fileRailOpen, setChatOpen, toggleFileRail]);
  const [readerFocused, setReaderFocused] = useState(false);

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
    if (filesRefetchError) toast.error("Couldn't update the list of changes", { message: filesRefetchError.message });
  }, [filesRefetchError]);

  useEffect(() => {
    resetSession();
    return resetSession;
  }, [resetSession, reviewId]);
  const resetDiscussions = useDiscussionViewStore((state) => state.resetSession);
  useEffect(() => {
    resetDiscussions();
    return resetDiscussions;
  }, [resetDiscussions, reviewId]);
  useEffect(() => setSelection(null), [setSelection, snapshotId]);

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
  const edit = useEditMode({ review: review.data, refresh: refreshAndWait, recheck });
  useEffect(() => {
    if (edit.editing) setChatExpanded(false);
  }, [edit.editing]);

  const stale = review.data?.staleness.stale === true;
  const linked = (review.data?.changeRequest ?? null) !== null;
  const clearActiveFilter = useCallback(() => setEdited(EMPTY_FILTER), []);
  useOpenAtFile({
    ready: list !== undefined,
    readsDisk: review.data !== undefined && review.data.snapshot.headKind !== 'commit',
    stale,
    refreshing,
    refresh: refreshNow,
    files: shown,
    hiddenCount: list ? Math.max(0, list.total - shown.length) : 0,
    onClearFilter: clearActiveFilter,
    strip: stripRef,
  });

  const toggleOverview = useCallback(() => {
    setChatExpanded(false);
    if (overviewRef.current?.contains(document.activeElement)) {
      bodyEl?.focus();
      return;
    }
    const { overview, setOverview } = useForgeViewStore.getState();
    if (overview !== 'pinned') setOverview('pinned');
    setTimeout(() => document.querySelector<HTMLElement>('[data-review-overview]')?.focus(), 0);
  }, [bodyEl]);

  useReviewKeyboardActions({
    enabled: review.data !== undefined,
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
    toggleEdit: edit.toggle,
    toggleChat,
    swapChatSide,
    toggleOverview,
    refreshNow,
    stepCode,
    zoomBy,
    zoomTo,
    onRequestFilterPath: setFilterRequest,
  });

  const applyPreset = useCallback(
    (preset: Wire.PresetDto) => {
      setEdited(preset.filter);
      remember(preset);
    },
    [remember],
  );
  const leaveReview = useCallback(() => navigate(REVIEW_START_PATH), [navigate]);
  const openFromMap = useCallback((path: string) => zoomTo('strip', path), [zoomTo]);
  const selectRailFile = useCallback(
    (path: string) => (stripRef.current ? stripRef.current.scrollToPath(path) : zoomTo('strip', path)),
    [zoomTo],
  );
  const scrubRailFile = useCallback(
    (path: string) => (stripRef.current ? stripRef.current.scrollToPath(path, false) : setFocusedPath(path)),
    [setFocusedPath],
  );
  const closeReference = useCallback(() => setReference(null), []);
  const resetChatWidth = useCallback(() => setChatWidth(DEFAULT_CHAT_PX), [setChatWidth]);
  const { reviewWithAi: runReviewWithAi } = chatActions;
  const reviewWithAi = useCallback(() => void runReviewWithAi(), [runReviewWithAi]);
  const setZoomLevel = useCallback((level: ZoomLevel) => zoomTo(level), [zoomTo]);
  useEffect(() => registerEditorFlush(flushColumnEdits), []);

  const columnsMin = fileListShown ? FILE_RAIL_PX + STRIP_READABLE_PX : STRIP_MIN_PX;
  const { readerAvailableWidth, chatMin, chatMax, chatPx } = useDockedSplitLayout({
    rowWidth,
    primaryMinWidth: columnsMin,
    chatMinWidth: MIN_CHAT_PX,
    chatMaxWidth: MAX_CHAT_PX,
    chatWidth,
    chatOpen,
    chatExpanded: wideChat,
    readerFocused,
  });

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

  const chatColumn = chatOpen && (
    <ReviewChatDock
      reviewId={reviewId}
      threads={threads}
      focusRequest={focusRequest}
      comparison={reviewComparison}
      lens={reviewLens}
      chatSide={chatSide}
      wideChat={wideChat}
      chatPx={chatPx}
      chatMin={chatMin}
      chatMax={chatMax}
      onResize={setChatWidth}
      onReset={resetChatWidth}
      onToggleExpand={toggleChatExpanded}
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
          fileListShown={fileListInView}
          onToggleFileList={toggleFileList}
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
        <div ref={setRow} className="flex min-h-0 flex-1">
          {chatSide === 'left' && chatColumn}
          <ReviewCanvasBody
            reviewId={reviewId}
            review={review.data}
            root={root}
            list={list}
            filesError={files.isError ? files.error : null}
            shown={shown}
            focusedPath={focusedPath}
            zoom={zoom}
            wideChat={wideChat}
            fileListShown={fileListShown}
            columnKeep={columnKeep}
            changeRequestUrl={changeRequestUrl}
            reference={reference}
            stripRef={stripRef}
            overviewRef={overviewRef}
            onBodyElement={setBodyEl}
            onClearFilter={clearActiveFilter}
            onOpenFromMap={openFromMap}
            onSelectRailFile={selectRailFile}
            onScrubRailFile={scrubRailFile}
            onAskChat={chatActions.askChat}
            onCloseReference={closeReference}
          />
          {chatSide === 'right' && chatColumn}
          <ReaderPane
            rowWidth={rowWidth}
            availableWidth={readerAvailableWidth}
            resetKey={`${reviewId}:${threads.activeId ?? ''}`}
            onFocusChange={setReaderFocused}
          />
        </div>
        <ReviewFooter
          review={review.data}
          files={shown}
          zoom={zoom}
          onZoom={setZoomLevel}
          codePx={codePx}
          onCodeSize={stepCode}
        />
        <SubmitReviewHost review={review.data} />
        {root !== null && <ReviewLeaveGuard reviewId={reviewId} root={root} />}
      </div>
    </ReviewChatActionsContext.Provider>
  );
}

/**
 * Review: git changes, one column per file. With `?review=<id>` it opens that
 * review; otherwise it is the start screen, with `?root=<path>` asking for one
 * repository by name.
 */
export function ReviewPage() {
  const [params] = useSearchParams();
  const reviewId = params.get('review');
  const root = params.get('root');
  const flipPath = params.get('path');
  const cycleToolbar = useReviewViewStore((state) => state.cycleToolbar);
  const open = useReview(reviewId);
  useReviewPaletteCommands({ root: open.data?.root ?? root, reviewOpen: reviewId !== null, onToggleToolbar: cycleToolbar });
  const [hostsOpen, setHostsOpen] = useState(false);
  const needHost = useCallback(() => setHostsOpen(true), []);
  usePasteChangeRequest({ root: open.data?.root ?? root, onNeedsHost: needHost });

  return (
    <ForgeReviewProvider key={reviewId ?? ''} review={open.data}>
      {reviewId ? (
        <ReviewWorkspace key={reviewId} reviewId={reviewId} />
      ) : root !== null && flipPath !== null ? (
        <FlipIn key={`${root}:${flipPath}`} root={root} path={flipPath} line={params.get('line')} />
      ) : (
        <ReviewStart root={root} />
      )}
      {hostsOpen && <ForgeHostsDialog onClose={() => setHostsOpen(false)} />}
    </ForgeReviewProvider>
  );
}
