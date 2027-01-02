const FENCE_OPEN_REGEX = /^ {0,3}(`{3,}|~{3,})/;
const FENCE_CLOSE_REGEX = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;
const MATH_FENCE_REGEX = /^\s*\$\$\s*$/;
const BLANK_LINE_REGEX = /^\s*$/;
const CONTINUATION_LINE_REGEX = /^(?:(?: {2,}|\t)|\s{0,3}(?:(?:[-*+]|\d+[.)])\s|>|\[[^\]]+\]:)|\s*\|)/;
/**
 * A last line that may still turn into a list item, a link definition, or a
 * fenced code block: `2`, `2.`, and `` `` `` are unfinished prefixes until the
 * next character clarifies whether a continuation or fence begins.
 */
const UNFINISHED_CONTINUATION_REGEX = /^ {0,3}(?:[-*+]|\d+[.)]?|\[[^\]]*\]?|`{1,2}|~{1,2})$/;
const LIST_ITEM_REGEX = /^ {0,3}(?:[-*+]|\d+[.)])\s/;

export interface StreamingMarkdownBlocks {
  /** Completed top-level Markdown blocks whose content will not change as more tokens arrive. */
  settled: string[];
  /** The active trailing block still receiving streamed tokens. */
  tail: string;
}

/**
 * Incremental cursor state for streaming markdown splitting.
 * Because split boundaries are strictly monotonic as tokens append, we cache
 * the offset of the last settled split so subsequent chunks only scan the
 * trailing unsettled slice in O(tail) instead of rescanning from byte 0.
 */
export interface IncrementalMarkdownSplitState extends StreamingMarkdownBlocks {
  /** Exact content string this snapshot was computed from. */
  lastContent: string;
  /** Prefix `content.slice(0, settledEndOffset)` already finalized into `settled`. */
  settledPrefix: string;
  /** Character offset in `content` where `tail` begins. */
  settledEndOffset: number;
}

function matchFenceOpen(line: string): { char: '`' | '~'; len: number } | null {
  const fenceMatch = FENCE_OPEN_REGEX.exec(line);
  if (!fenceMatch) return null;
  const marker = fenceMatch[1]!;
  const char = marker[0] as '`' | '~';
  // Backtick info strings cannot contain backticks in CommonMark.
  if (char === '`' && line.slice(fenceMatch.index + fenceMatch[0].length).includes('`')) {
    return null;
  }
  return { char, len: marker.length };
}

interface LineSpan {
  start: number;
  end: number;
  text: string;
}

function scanLines(source: string): LineSpan[] {
  const lines: LineSpan[] = [];
  let start = 0;
  const len = source.length;
  while (start <= len) {
    const nl = source.indexOf('\n', start);
    const end = nl === -1 ? len : nl;
    lines.push({ start, end, text: source.slice(start, end) });
    if (nl === -1) break;
    start = nl + 1;
  }
  return lines;
}

function scanSlice(source: string): { settled: string[]; tail: string; settledEndOffset: number } {
  if (!source.includes('\n\n')) {
    return { settled: [], tail: source, settledEndOffset: 0 };
  }

  const lines = scanLines(source);
  const settled: string[] = [];

  let fenceChar: '`' | '~' | null = null;
  let fenceLen = 0;
  let inMathBlock = false;
  let blockStartIdx = 0;
  let blockHasListItem = false;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!.text;

    if (fenceChar !== null) {
      const closeMarker = FENCE_CLOSE_REGEX.exec(line)?.[1];
      if (closeMarker?.[0] === fenceChar && closeMarker.length >= fenceLen) {
        fenceChar = null;
        fenceLen = 0;
      }
      continue;
    }

    if (MATH_FENCE_REGEX.test(line)) {
      inMathBlock = !inMathBlock;
      continue;
    }

    if (inMathBlock) {
      continue;
    }

    const openFence = matchFenceOpen(line);
    if (openFence) {
      fenceChar = openFence.char;
      fenceLen = openFence.len;
      continue;
    }

    if (BLANK_LINE_REGEX.test(line)) {
      let nextIdx = i + 1;
      while (nextIdx < lines.length && BLANK_LINE_REGEX.test(lines[nextIdx]!.text)) {
        nextIdx += 1;
      }

      if (nextIdx < lines.length) {
        const nextLine = lines[nextIdx]!.text;
        const openNextFence = matchFenceOpen(nextLine);
        const mayStillContinue = nextIdx === lines.length - 1
          && (UNFINISHED_CONTINUATION_REGEX.test(nextLine) || openNextFence?.char === '`');
        // An indented fence belongs to the list item above it, and starts a
        // block of its own under anything else.
        const continues = CONTINUATION_LINE_REGEX.test(nextLine)
          && (openNextFence === null || blockHasListItem);
        if (!mayStillContinue && !continues) {
          const blockStartOffset = lines[blockStartIdx]!.start;
          const blockEndOffset = i > blockStartIdx ? lines[i - 1]!.end : blockStartOffset;
          const block = source.slice(blockStartOffset, blockEndOffset);
          if (block.trim().length > 0) {
            settled.push(block);
            blockStartIdx = nextIdx;
            blockHasListItem = false;
          }
        }
      }
      i = nextIdx - 1;
      continue;
    }

    if (!blockHasListItem && LIST_ITEM_REGEX.test(line)) {
      blockHasListItem = true;
    }
  }

  const settledEndOffset = lines[blockStartIdx]?.start ?? source.length;
  const tail = settledEndOffset === 0 ? source : source.slice(settledEndOffset);
  return { settled, tail, settledEndOffset };
}

/**
 * Incrementally split streaming Markdown using an offset cursor so previously
 * settled blocks are never re-scanned or re-allocated as tokens append.
 */
export function splitStreamingMarkdownIncremental(
  content: string,
  prev: IncrementalMarkdownSplitState | null,
): IncrementalMarkdownSplitState {
  if (prev?.lastContent === content) {
    return prev;
  }

  if (
    prev
    && prev.settledEndOffset > 0
    && content.length >= prev.settledEndOffset
    && content.startsWith(prev.settledPrefix)
  ) {
    const suffix = content.slice(prev.settledEndOffset);
    const delta = scanSlice(suffix);
    if (delta.settled.length === 0) {
      return {
        settled: prev.settled,
        tail: delta.tail,
        lastContent: content,
        settledPrefix: prev.settledPrefix,
        settledEndOffset: prev.settledEndOffset,
      };
    }
    const nextEndOffset = prev.settledEndOffset + delta.settledEndOffset;
    return {
      settled: [...prev.settled, ...delta.settled],
      tail: delta.tail,
      lastContent: content,
      settledPrefix: content.slice(0, nextEndOffset),
      settledEndOffset: nextEndOffset,
    };
  }

  const full = scanSlice(content);
  return {
    settled: full.settled,
    tail: full.tail,
    lastContent: content,
    settledPrefix: full.settledEndOffset > 0 ? content.slice(0, full.settledEndOffset) : '',
    settledEndOffset: full.settledEndOffset,
  };
}

/**
 * Split streaming Markdown into immutable completed top-level blocks and an
 * active trailing block so only the tail needs to be re-parsed as tokens arrive.
 *
 * Never splits inside fenced code blocks, `$$` math blocks, loose lists,
 * blockquotes, tables, indented continuations, or reference link definitions.
 */
export function splitStreamingMarkdown(content: string): StreamingMarkdownBlocks {
  const { settled, tail } = scanSlice(content);
  return { settled, tail };
}
