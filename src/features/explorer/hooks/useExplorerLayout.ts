import { useCallback, useEffect, useRef, useState } from 'react';

import { useExplorerStore } from '@/features/explorer/stores/explorerStore';
import { useDockedSplitLayout } from '@/features/reading';
import { useLocalStorageFlag } from '@/shared/hooks/useLocalStorageFlag';

const TREE_WIDTH_KEY = 'explorer.treeWidth';
const TREE_HIDDEN_KEY = 'explorer.treeHidden';
const CHAT_WIDTH_KEY = 'explorer.chatWidth';

export const TREE_DEFAULT = 240;
export const CHAT_DEFAULT = 440;
export const TREE_MIN = 160;
export const CHAT_MIN = 340;
/** The file view keeps at least this much between the tree and the chat. */
export const VIEWER_MIN = 320;

function readWidth(key: string, fallback: number): number {
  try {
    const value = Number(localStorage.getItem(key));
    return Number.isFinite(value) && value > 0 ? value : fallback;
  } catch {
    return fallback;
  }
}

function writeWidth(key: string, value: number): void {
  try {
    localStorage.setItem(key, String(Math.round(value)));
  } catch {
    // Preference only.
  }
}

export interface ExplorerPaneWidthInputs {
  rowWidth: number;
  treeWidth: number;
  chatWidth: number;
  treeHidden: boolean;
}

export interface ExplorerPaneFloors {
  room: number;
  treeFloor: number;
  chatFloorForTree: number;
  tree: number;
}

/**
 * Computes responsive pane floors and provisional tree width.
 *
 * Each column yields before the file view does; the view keeps `VIEWER_MIN`.
 * At 800px window minWidth (rowWidth ~732px), tree/chat floors shrink
 * gracefully so tree + viewer + chat never overflow the row or crush `<main>`.
 */
export function computeExplorerPaneWidths({
  rowWidth,
  treeWidth,
  chatWidth,
  treeHidden,
}: ExplorerPaneWidthInputs): ExplorerPaneFloors {
  const room = Math.max(0, rowWidth - VIEWER_MIN);
  const treeFloor = treeHidden
    ? 0
    : rowWidth > 0 && room < TREE_MIN + CHAT_MIN
      ? Math.min(TREE_MIN, Math.max(120, Math.floor(room * (TREE_MIN / (TREE_MIN + CHAT_MIN)))))
      : TREE_MIN;
  const chatFloorForTree =
    rowWidth > 0 && !treeHidden && room < TREE_MIN + CHAT_MIN
      ? Math.min(CHAT_MIN, Math.max(220, room - treeFloor))
      : CHAT_MIN;
  const provisionalChat = rowWidth
    ? Math.min(chatWidth, Math.max(chatFloorForTree, room - treeFloor))
    : chatWidth;
  const tree = treeHidden
    ? 0
    : rowWidth
      ? Math.min(treeWidth, Math.max(treeFloor, room - provisionalChat))
      : treeWidth;

  return { room, treeFloor, chatFloorForTree, tree };
}

/**
 * Manages Explorer's split pane widths, persisted tree visibility,
 * wide-screen chat expansion, `Cmd+\` shortcut, and responsive ResizeObserver.
 */
export function useExplorerLayout(rootPath: string | null) {
  const [treeWidth, setTreeWidthState] = useState(() => readWidth(TREE_WIDTH_KEY, TREE_DEFAULT));
  const [chatWidth, setChatWidthState] = useState(() => readWidth(CHAT_WIDTH_KEY, CHAT_DEFAULT));
  const [treeHidden, setTreeHidden] = useLocalStorageFlag(TREE_HIDDEN_KEY);
  const [chatExpanded, setChatExpanded] = useState(false);
  const [readerFocused, setReaderFocused] = useState(false);
  const [rowWidth, setRowWidth] = useState(0);

  const openPath = useExplorerStore((state) => state.openPath);
  const highlightNonce = useExplorerStore((state) => state.highlight?.nonce ?? 0);
  const rowRef = useRef<HTMLDivElement>(null);

  const setTreeWidth = useCallback((next: number) => {
    setTreeWidthState(next);
    writeWidth(TREE_WIDTH_KEY, next);
  }, []);

  const resetTreeWidth = useCallback(() => {
    setTreeWidth(TREE_DEFAULT);
  }, [setTreeWidth]);

  const setChatWidth = useCallback((next: number) => {
    setChatWidthState(next);
    writeWidth(CHAT_WIDTH_KEY, next);
  }, []);

  const resetChatWidth = useCallback(() => {
    setChatWidth(CHAT_DEFAULT);
  }, [setChatWidth]);

  const toggleTreeHidden = useCallback(() => {
    setTreeHidden((hidden) => !hidden);
  }, [setTreeHidden]);

  const toggleChatExpanded = useCallback(() => {
    setChatExpanded((value) => !value);
  }, []);

  useEffect(() => {
    setChatExpanded(false);
  }, [rootPath]);

  // Clicking a file or line reference in wide-screen chat restores the split view so the file is visible.
  const prevReveal = useRef({ openPath, highlightNonce });
  useEffect(() => {
    const prev = prevReveal.current;
    if (prev.openPath !== openPath || prev.highlightNonce !== highlightNonce) {
      prevReveal.current = { openPath, highlightNonce };
      setChatExpanded(false);
    }
  }, [openPath, highlightNonce]);

  // ⌘\ hides and shows the folder tree, as it does Chat's sidebar.
  useEffect(() => {
    if (!rootPath || chatExpanded) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key === '\\') {
        event.preventDefault();
        setTreeHidden((hidden) => !hidden);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [rootPath, chatExpanded, setTreeHidden]);

  useEffect(() => {
    const element = rowRef.current;
    if (!element || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => setRowWidth(element.clientWidth));
    observer.observe(element);
    setRowWidth(element.clientWidth);
    return () => observer.disconnect();
  }, [rootPath]);

  const { room, treeFloor, chatFloorForTree, tree } = computeExplorerPaneWidths({
    rowWidth,
    treeWidth,
    chatWidth,
    treeHidden,
  });

  const {
    readerAvailableWidth,
    activeReaderWidth,
    chatMin: effectiveChatMin,
    chatMax: effectiveChatMax,
    chatPx: chat,
  } = useDockedSplitLayout({
    rowWidth,
    primaryMinWidth: tree + VIEWER_MIN,
    chatMinWidth: chatFloorForTree,
    chatWidth,
    chatOpen: true,
    chatExpanded,
    readerFocused,
  });
  const treeMax = Math.max(treeFloor, room - chat - activeReaderWidth);

  return {
    rowRef,
    rowWidth,
    tree,
    treeFloor,
    treeMax,
    treeHidden,
    toggleTreeHidden,
    setTreeWidth,
    resetTreeWidth,
    chat,
    effectiveChatMin,
    effectiveChatMax,
    chatExpanded,
    toggleChatExpanded,
    setChatWidth,
    resetChatWidth,
    readerAvailableWidth,
    setReaderFocused,
  };
}
