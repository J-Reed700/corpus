import { MarkdownFenceReader } from '@/utils/chat/markdownFences';

const MATH_FENCE_REGEX = /^\s*\$\$\s*$/;
const BLANK_LINE_REGEX = /^\s*$/;
const CONTINUATION_LINE_REGEX = /^(?:(?: {2,}|\t)|\s{0,3}(?:(?:[-*+]|\d+[.)])\s|>|\[[^\]]+\]:)|\s*\|)/;
/**
 * A last line that may still turn into a list item or a link definition: `2`
 * and `2.` are paragraphs until the space after them arrives.
 */
const UNFINISHED_CONTINUATION_REGEX = /^ {0,3}(?:[-*+]|\d+[.)]?|\[[^\]]*\]?)$/;

export interface StreamingMarkdownBlocks {
  /** Completed top-level Markdown blocks whose content will not change as more tokens arrive. */
  settled: string[];
  /** The active trailing block still receiving streamed tokens. */
  tail: string;
}

/**
 * Split streaming Markdown into immutable completed top-level blocks and an
 * active trailing block so only the tail needs to be re-parsed as tokens arrive.
 *
 * Never splits inside fenced code blocks, `$$` math blocks, loose lists,
 * blockquotes, tables, indented continuations, or reference link definitions.
 */
export function splitStreamingMarkdown(content: string): StreamingMarkdownBlocks {
  if (!content.includes('\n\n')) {
    return { settled: [], tail: content };
  }

  const lines = content.split('\n');
  const settled: string[] = [];

  const fences = new MarkdownFenceReader();
  let inMathBlock = false;
  let blockStart = 0;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!;

    if (!inMathBlock && fences.read(line)) {
      continue;
    }

    if (MATH_FENCE_REGEX.test(line)) {
      inMathBlock = !inMathBlock;
      continue;
    }

    if (inMathBlock) {
      continue;
    }

    if (BLANK_LINE_REGEX.test(line)) {
      let nextIdx = i + 1;
      while (nextIdx < lines.length && BLANK_LINE_REGEX.test(lines[nextIdx]!)) {
        nextIdx += 1;
      }

      if (nextIdx < lines.length) {
        const nextLine = lines[nextIdx]!;
        const openNextFence = fences.fenceOpenedBy(nextLine);
        const mayStillContinue = nextIdx === lines.length - 1
          && (UNFINISHED_CONTINUATION_REGEX.test(nextLine) || openNextFence?.char === '`');
        // An indented fence belongs to the list item above it, and starts a
        // block of its own under anything else.
        const continues = CONTINUATION_LINE_REGEX.test(nextLine)
          && (openNextFence === null || openNextFence.container > 0);
        if (!mayStillContinue && !continues) {
          const block = lines.slice(blockStart, i).join('\n');
          if (block.trim().length > 0) {
            settled.push(block);
            blockStart = nextIdx;
          }
        }
      }
      i = nextIdx - 1;
    }
  }

  const tail = lines.slice(blockStart).join('\n');
  return { settled, tail };
}
