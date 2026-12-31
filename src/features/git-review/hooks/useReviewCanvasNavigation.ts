import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { useDockedSplitLayout } from '@/features/reading';
import type * as Wire from '@/lib/bindings';

import { useElementWidth } from './useElementWidth';
import { usePinchZoom } from './usePinchZoom';
import { useZoomFlip } from './useZoomFlip';
import { createColumnKeep } from '../components/columnKeep';
import { stepZoom, type ZoomLevel } from '../model/zoom';
import { useForgeViewStore } from '../stores/forgeViewStore';
import { DEFAULT_CHAT_PX, MAX_CHAT_PX, MIN_CHAT_PX, useReviewViewStore } from '../stores/reviewViewStore';

import type { ColumnStripHandle } from '../components/columnTypes';
import type { ReferenceRequest } from '../model/reference';

/** With no file list beside them, the columns keep at least this much of the row, whatever the chat is dragged to. */
const STRIP_MIN_PX = 480;
/** The file list's own width, as `FileRail` draws it. */
const FILE_RAIL_PX = 232;
/** With the file list and the chat both open, a strip narrower than this shows no readable line of a diff. */
const STRIP_READABLE_PX = 280;

export interface UseReviewCanvasNavigationOptions {
  list: Wire.FileChangeListDto | undefined;
  editing: boolean;
}

/**
 * Owns the review canvas's layout and navigation state: strip/overview refs,
 * zoom & FLIP transitions, wide-chat expansion & deferred strip reveals,
 * reference column requests, file rail crowding, and split-pane widths.
 */
export function useReviewCanvasNavigation({ list, editing }: UseReviewCanvasNavigationOptions) {
  const stripRef = useRef<ColumnStripHandle>(null);
  /** The linked change request's column, and the columns' own place: `o` goes to one and back to the other. */
  const overviewRef = useRef<HTMLElement>(null);
  /** The strip's own place, for `o` to return to and for the pinch to be heard on. */
  const [bodyEl, setBodyEl] = useState<HTMLDivElement | null>(null);
  const [columnKeep] = useState(createColumnKeep);

  const setFocusedPath = useReviewViewStore((state) => state.setFocusedPath);
  const fileRailOpen = useReviewViewStore((state) => state.fileRailOpen);
  const toggleFileRail = useReviewViewStore((state) => state.toggleFileRail);
  const zoom = useReviewViewStore((state) => state.zoom);
  const chatOpen = useReviewViewStore((state) => state.chatOpen);
  const setChatOpen = useReviewViewStore((state) => state.setChatOpen);
  const chatWidth = useReviewViewStore((state) => state.chatWidth);
  const setChatWidth = useReviewViewStore((state) => state.setChatWidth);

  const [chatExpanded, setChatExpanded] = useState(false);
  const wideChat = chatOpen && chatExpanded;
  const wideChatRef = useRef(wideChat);
  wideChatRef.current = wideChat;
  const toggleChatExpanded = useCallback(() => setChatExpanded((value) => !value), []);

  useEffect(() => {
    if (!chatOpen) setChatExpanded(false);
  }, [chatOpen]);
  useEffect(() => {
    if (editing) setChatExpanded(false);
  }, [editing]);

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

  const [reference, setReference] = useState<ReferenceRequest | null>(null);
  const referenceCount = useRef(0);
  const openReference = useCallback((request: Omit<ReferenceRequest, 'nonce'>) => {
    setChatExpanded(false);
    referenceCount.current += 1;
    setReference({ ...request, nonce: referenceCount.current });
  }, []);
  const closeReference = useCallback(() => setReference(null), []);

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
  const columnsMin = fileListShown ? FILE_RAIL_PX + STRIP_READABLE_PX : STRIP_MIN_PX;
  const splitLayout = useDockedSplitLayout({
    rowWidth,
    primaryMinWidth: columnsMin,
    chatMinWidth: MIN_CHAT_PX,
    chatMaxWidth: MAX_CHAT_PX,
    chatWidth,
    chatOpen,
    chatExpanded: wideChat,
    readerFocused,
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

  const openFromMap = useCallback((path: string) => zoomTo('strip', path), [zoomTo]);
  const selectRailFile = useCallback(
    (path: string) => (stripRef.current ? stripRef.current.scrollToPath(path) : zoomTo('strip', path)),
    [zoomTo],
  );
  const scrubRailFile = useCallback(
    (path: string) => (stripRef.current ? stripRef.current.scrollToPath(path, false) : setFocusedPath(path)),
    [setFocusedPath],
  );
  const resetChatWidth = useCallback(() => setChatWidth(DEFAULT_CHAT_PX), [setChatWidth]);
  const setZoomLevel = useCallback((level: ZoomLevel) => zoomTo(level), [zoomTo]);

  return {
    stripRef,
    overviewRef,
    setBodyEl,
    columnKeep,
    wideChat,
    toggleChatExpanded,
    zoom,
    zoomTo,
    zoomBy,
    setZoomLevel,
    revealing,
    reference,
    openReference,
    closeReference,
    setRow,
    rowWidth,
    fileListShown,
    fileListInView,
    toggleFileList,
    setReaderFocused,
    splitLayout,
    toggleOverview,
    openFromMap,
    selectRailFile,
    scrubRailFile,
    resetChatWidth,
  };
}
