import { useCitationDisplayStore } from '@/features/reading/stores/citationDisplayStore';
import {
  READER_MAX_WIDTH,
  READER_MIN_CHAT_WIDTH,
  READER_MIN_WIDTH,
  useReaderStore,
} from '@/features/reading/stores/readerStore';

/** Matches `READER_FOCUSED_CHAT_WIDTH` in `ReaderPane` without pulling heavy viewers. */
const READER_FOCUSED_CHAT_WIDTH = 320;
/** Hard lower floor so chat never collapses below readable controls even at 800px window width. */
const CHAT_GRACEFUL_FLOOR_PX = 240;

export interface UseDockedSplitLayoutOptions {
  /** Measured width of the outer flex row (`0` before ResizeObserver measures). */
  rowWidth: number;
  /** Minimum width reserved for the primary workspace pane(s) beside chat + reader. */
  primaryMinWidth: number;
  /** Preferred minimum width for the chat column at comfortable viewport widths. */
  chatMinWidth: number;
  /** Optional upper cap for the chat column (e.g. `MAX_CHAT_PX` in Review). */
  chatMaxWidth?: number;
  /** User's remembered chat width. */
  chatWidth: number;
  /** Whether the chat column is currently visible. */
  chatOpen: boolean;
  /** Whether the chat column is expanded to cover the primary pane. */
  chatExpanded: boolean;
  /** Whether the docked `ReaderPane` is currently in expanded/focused mode. */
  readerFocused: boolean;
}

export interface DockedSplitLayout {
  readerOpen: boolean;
  readerAvailableWidth: number;
  readerCanDock: boolean;
  dockedReaderWidth: number;
  activeReaderWidth: number;
  /** Effective minimum width for the chat column (gracefully scales at 800px window minWidth). */
  chatMin: number;
  /** Maximum width the chat column may occupy without crushing primary pane or docked reader. */
  chatMax: number;
  /** Clamped pixel width to render the chat column at. */
  chatPx: number;
}

/**
 * Shared docked-reader and split-pane budget computation for workspaces that
 * pair a primary surface with a resizable chat column and third-pane `ReaderPane`
 * (`ExplorerPage` and `ReviewPage`).
 */
export function useDockedSplitLayout({
  rowWidth,
  primaryMinWidth,
  chatMinWidth,
  chatMaxWidth,
  chatWidth,
  chatOpen,
  chatExpanded,
  readerFocused,
}: UseDockedSplitLayoutOptions): DockedSplitLayout {
  const readerSession = useReaderStore((state) => state.session);
  const readerWidth = useReaderStore((state) => state.width);
  const showCitations = useCitationDisplayStore((state) => state.visible);

  const readerOpen = Boolean(
    readerSession?.citations[readerSession.index] &&
      (!readerSession.citing || showCitations),
  );

  const readerAvailableWidth =
    !chatOpen || chatExpanded ? rowWidth : Math.max(0, rowWidth - primaryMinWidth);
  const readerCanDock =
    readerOpen && readerAvailableWidth >= READER_MIN_CHAT_WIDTH + READER_MIN_WIDTH;

  const dockedReaderWidth = readerCanDock
    ? Math.min(
        readerWidth,
        Math.max(
          READER_MIN_WIDTH,
          Math.min(READER_MAX_WIDTH, rowWidth * 0.6, readerAvailableWidth - READER_MIN_CHAT_WIDTH),
        ),
      )
    : 0;

  const activeReaderWidth =
    readerCanDock && readerFocused
      ? Math.max(dockedReaderWidth, readerAvailableWidth - READER_FOCUSED_CHAT_WIDTH)
      : dockedReaderWidth;

  const dockedChatFloor =
    readerCanDock && readerFocused
      ? Math.min(chatMinWidth, READER_FOCUSED_CHAT_WIDTH)
      : chatMinWidth;

  // At the desktop window's 800px minWidth (rowWidth ~732px), allow chat to
  // yield gracefully below its comfortable floor so the primary pane isn't crushed.
  const roomForChat = rowWidth > 0 ? Math.max(0, rowWidth - primaryMinWidth) : chatWidth;
  const chatMin =
    rowWidth > 0 && roomForChat < dockedChatFloor
      ? Math.min(dockedChatFloor, Math.max(CHAT_GRACEFUL_FLOOR_PX, roomForChat))
      : dockedChatFloor;

  const unclampedMax =
    rowWidth > 0
      ? Math.max(chatMin, chatMaxWidth !== undefined ? Math.min(chatMaxWidth, roomForChat) : roomForChat)
      : (chatMaxWidth ?? Math.max(chatMin, chatWidth));

  const chatMax = readerCanDock
    ? Math.max(chatMin, Math.min(unclampedMax, readerAvailableWidth - activeReaderWidth))
    : unclampedMax;

  const chatPx = rowWidth > 0 ? Math.max(chatMin, Math.min(chatWidth, chatMax)) : chatWidth;

  return {
    readerOpen,
    readerAvailableWidth,
    readerCanDock,
    dockedReaderWidth,
    activeReaderWidth,
    chatMin,
    chatMax,
    chatPx,
  };
}
