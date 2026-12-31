import type { Side } from '../model/anchors';
import type { ReviewAction } from '../model/keymap';
import type { LineSelection } from '../stores/reviewViewStore';

/** What a column does for the keys that read its diff (design §12.8). */
export interface DiffViewHandle {
  /** Moves to the next (1) or previous (-1) change, wrapping at the ends; `false` when the diff has none. */
  goToChange: (direction: 1 | -1) => boolean;
  /** Scrolls the column a page down (1) or up (-1). */
  scrollPage: (direction: 1 | -1) => void;
  /** Opens the find bar over the column's code. */
  openSearch: () => void;
  /**
   * The change the reader is at, as lines to comment on: the one the cursor is in (where `j` and `k` left it),
   * else the next after it. `null` when the diff has no change.
   */
  currentChange: () => LineSelection | null;
  /** Scrolls lines of one version to the middle, opening the run of unchanged lines that holds them. */
  revealLines: (side: Side, startLine: number) => void;
  /** What the head's editor holds, as the file's text; `null` when this diff is not being edited. */
  text: () => string | null;
  /** Saves what the head's editor holds, as ⌘S does there; `false` when this diff is not being edited. */
  save: () => boolean;
}

/** What the page asks of the strip (design §12.8). */
export interface ColumnStripHandle {
  /** Runs a strip action (column and change navigation, viewed, collapse, width, first and last). `false` if the strip doesn't handle it. */
  handle: (action: ReviewAction) => boolean;
  /** Scrolls to a column; it glides unless `smooth` is `false`, as the strip's own scrubbing and a first arrival ask. */
  scrollToPath: (path: string, smooth?: boolean) => void;
  /** Picks lines of a column, brings them to the middle and opens the run of unchanged lines that holds them. */
  revealLines: (path: string, side: 'base' | 'head', startLine: number, lineCount: number) => void;
}

/** What "ask the chat" is about: the file the reader is in and, if they picked lines, which (design §12.8, §10.3). */
export interface AskChatFocus {
  path: string;
  side: 'base' | 'head';
  selection: { start: number; count: number } | null;
}

/**
 * What the reader chose in one column, which scrolling it out of the strip and
 * back must not undo: reading past the size limit, showing the whole file,
 * showing an LFS file's pointer text, and the round it is compared with.
 */
export interface ColumnChoices {
  extended: boolean;
  wholeFile: boolean;
  pointer: boolean;
  /** The round whose version of the file the column's changes are counted from, instead of the base's; `null` for this round's own. */
  since: number | null;
}

export const NO_CHOICES: ColumnChoices = { extended: false, wholeFile: false, pointer: false, since: null };
