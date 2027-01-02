import {
  markIndex,
  QUOTE_END,
  QUOTE_START,
  writeMarksAsNumbers,
} from '@/utils/chat/replyPieces';

import { FORMULA, formulaSource, selectedTextWithFormulas, VIEWER_CONTROLS } from '../extensions/math';

const OPEN_QUOTE_PAIR = new RegExp(`\u201c${QUOTE_START}`, 'g');
const CLOSE_QUOTE_PAIR = new RegExp(`\u201d${QUOTE_END}`, 'g');

/** What a selection of a drawn answer puts on the clipboard. */
export interface CopiedSelection {
  text: string;
  /** `null` inside a single formula, which has nothing to format. */
  html: string | null;
}

/**
 * The selection as it should be pasted elsewhere, or null when the browser's
 * own copy is already right: nothing in it is a mark or a formula.
 */
export function copiedSelection(selection: Selection, marks: readonly number[]): CopiedSelection | null {
  const range = selection.getRangeAt(0);
  const withFormulas = selectedTextWithFormulas(range);
  const rawText = withFormulas ?? selection.toString();
  const text = withNumbersForMarks(rawText, marks);
  if (text === rawText && withFormulas === null) return null;
  return { text, html: copiedHtml(range.cloneContents(), marks) };
}

function withNumbersForMarks(rawText: string, marks: readonly number[]): string {
  // Quotes render a visible curly quote immediately before the hidden private-use
  // marker, and unlinked marks render `[n]` immediately before their hidden marker.
  // Collapse those adjacent pairs before expanding remaining citation marks so
  // copied prose never duplicates quotes or bracketed numbers.
  let normalized = rawText
    .replace(OPEN_QUOTE_PAIR, '\u201c')
    .replace(CLOSE_QUOTE_PAIR, '\u201d');
  if (marks.length > 0 && normalized.includes('\uE000')) {
    normalized = normalized.replace(
      /\[(\d+)\]\uE000([\uE001-\uE00A]+)\uE00B/g,
      (whole, written: string, captured: string) => {
        const number = marks[markIndex(captured)];
        return number !== undefined && String(number) === written ? `[${written}]` : whole;
      },
    );
  }
  return writeMarksAsNumbers(normalized, marks);
}

function copiedHtml(fragment: DocumentFragment, marks: readonly number[]): string | null {
  fragment.querySelectorAll(VIEWER_CONTROLS).forEach((control) => control.remove());
  fragment.querySelectorAll('.citation-hidden').forEach((hidden) => {
    // The same pairs as above: the mark's visible form is the text right before it.
    const visible = hidden.previousSibling?.textContent ?? '';
    const pair = withNumbersForMarks(visible + (hidden.textContent ?? ''), marks);
    if (pair === visible) hidden.remove();
  });
  // The element stays, so a note it is pasted into still reads a formula.
  fragment.querySelectorAll(FORMULA).forEach((formula) => formula.replaceChildren(formulaSource(formula)));
  const holder = document.createElement('div');
  holder.append(fragment);
  if (holder.childElementCount === 0) return null;
  const walker = document.createTreeWalker(holder, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    node.nodeValue = writeMarksAsNumbers(node.nodeValue ?? '', marks);
  }
  return holder.innerHTML;
}
