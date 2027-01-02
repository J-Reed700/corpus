/** A list marker with the one to four spaces that may precede its text. */
const LIST_MARKERS = /^(?:[ \t]*(?:[-*+]|\d{1,9}[.)])(?:[ \t]{1,4}(?![ \t])|[ \t]*$))+/;
const LIST_MARKER = /[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]*/g;
const FENCE = /^[ \t]*(`{3,}|~{3,})(.*)$/;
const TAB_STOP = 4;

export interface MarkdownFence {
  char: string;
  length: number;
  /** The column where the text of the list item holding the fence starts, 0 outside a list. */
  container: number;
}

/** The column reached after `text`, which starts at the beginning of a line. */
function columnAfter(text: string): number {
  let column = 0;
  for (const char of text) column += char === '\t' ? TAB_STOP - (column % TAB_STOP) : 1;
  return column;
}

function indentOf(line: string): number {
  return columnAfter(/^[ \t]*/.exec(line)![0]);
}

/**
 * Tells code from prose while walking markdown line by line, by CommonMark's
 * rules for fenced code: a fence may open on a list marker's own line
 * (`1. ```), is indented relative to its list item, closes with at least as
 * many of its own character, and ends with the list item that holds it.
 */
export class MarkdownFenceReader {
  private fence: MarkdownFence | null = null;
  /** The text columns of the list items the current line may belong to, outermost first. */
  private listColumns: number[] = [];
  private afterBlank = false;

  /** Whether the lines read so far end inside a fence that has not been closed. */
  get insideFence(): boolean {
    return this.fence !== null;
  }

  /** The fence `line` would open if it came next, outside any other fence. */
  fenceOpenedBy(line: string): MarkdownFence | null {
    const markers = LIST_MARKERS.exec(line)?.[0] ?? '';
    const match = FENCE.exec(line.slice(markers.length));
    if (!match) return null;
    const indent = indentOf(line);
    const holder = this.listColumns.filter((column) => column <= indent).at(-1) ?? 0;
    // Indented four columns past its container, a line is code of another kind or a paragraph's own text.
    if (indent - holder >= TAB_STOP) return null;
    const run = match[1]!;
    // Backticks later on the line make it inline code.
    if (run.startsWith('`') && match[2]!.includes('`')) return null;
    return { char: run[0]!, length: run.length, container: markers ? columnAfter(markers) : holder };
  }

  /** Reads the next line; true when it is part of fenced code, its opening and closing lines included. */
  read(line: string): boolean {
    const blank = line.trim() === '';
    if (this.fence) {
      if (blank) return true;
      if (indentOf(line) >= this.fence.container) {
        if (this.closes(line, this.fence)) this.fence = null;
        return true;
      }
      this.fence = null;
      this.afterBlank = true;
    }
    if (blank) {
      this.afterBlank = true;
      return false;
    }

    const markers = LIST_MARKERS.exec(line)?.[0] ?? '';
    const opened = this.fenceOpenedBy(line);
    // A line that follows text directly may be a lazy continuation of the list item above it.
    if (markers || opened || this.afterBlank) {
      const indent = indentOf(line);
      this.listColumns = this.listColumns.filter((column) => column <= indent);
    }
    let upToMarker = '';
    for (const [marker] of markers.matchAll(LIST_MARKER)) {
      upToMarker += marker;
      this.listColumns.push(columnAfter(upToMarker));
    }
    this.afterBlank = false;
    this.fence = opened;
    return opened !== null;
  }

  private closes(line: string, fence: MarkdownFence): boolean {
    const match = FENCE.exec(line);
    return match !== null
      && match[1]!.startsWith(fence.char)
      && match[1]!.length >= fence.length
      && match[2]!.trim() === ''
      && indentOf(line) - fence.container < TAB_STOP;
  }
}
