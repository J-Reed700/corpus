import MarkdownIt from 'markdown-it';

import { findReplyMarks } from '@/utils/chat/replyPieces';

import { fileRefFromHref } from '../extensions/fileRefs';
import { addMathSyntax } from '../extensions/mathSyntax';

import type { CalloutAlertType } from '../extensions/calloutAlerts';
import type { ClaimMark } from '../extensions/claimMarks';

type MdToken = ReturnType<MarkdownIt['parse']>[number];

export type MdInlineNode =
  | { type: 'text'; text: string }
  | { type: 'code_inline'; code: string }
  | { type: 'softbreak' }
  | { type: 'hardbreak' }
  | { type: 'math_inline'; latex: string; delimiter: string }
  | { type: 'strong'; children: MdInlineNode[] }
  | { type: 'em'; children: MdInlineNode[] }
  | { type: 's'; children: MdInlineNode[] }
  | { type: 'link'; href: string; title?: string; children: MdInlineNode[] }
  | { type: 'image'; src: string; alt: string; title?: string };

export interface MdTableCell {
  header: boolean;
  align?: 'left' | 'center' | 'right';
  children: MdInlineNode[];
}

export interface MdTableRow {
  sourceLines?: string;
  cells: MdTableCell[];
}

export interface MdListItem {
  sourceLines?: string;
  checked?: boolean;
  children: MdBlockNode[];
}

export type MdBlockNode =
  | { type: 'paragraph'; sourceLines?: string; children: MdInlineNode[] }
  | { type: 'heading'; level: 1 | 2 | 3 | 4 | 5 | 6; sourceLines?: string; children: MdInlineNode[] }
  | {
      type: 'blockquote';
      sourceLines?: string;
      callout?: CalloutAlertType;
      calloutMarker?: string;
      leadOnlyMarker?: boolean;
      children: MdBlockNode[];
    }
  | { type: 'bullet_list'; taskList: boolean; items: MdListItem[] }
  | { type: 'ordered_list'; start?: number; items: MdListItem[] }
  | { type: 'code_block'; code: string; language: string | null; sourceLines?: string }
  | { type: 'math_block'; latex: string; delimiter: string; sourceLines?: string }
  | { type: 'table'; head: MdTableRow[]; body: MdTableRow[] }
  | { type: 'hr' };

export interface BlockClaimSpan {
  /** Inclusive start offset in the block's flat non-code text stream. */
  start: number;
  /** Exclusive end offset in the block's flat non-code text stream. */
  end: number;
  claimIndex: number;
  verdict: ClaimMark['verdict'];
}

const ALERT_REGEX = /^\s*\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\](?:\r?\n|[ \t]+)?/i;
const TASK_PREFIX_REGEX = /^\[([ xX])\]\s+/;
const FILE_SCHEME_REGEX = /^file:/i;
const WORD_CHARACTER = /[\p{L}\p{N}]/u;
/** Shorter than this and a sentence could match somewhere it was never said. */
const MIN_COMPARABLE_LENGTH = 16;

function createParser(): MarkdownIt {
  const md = new MarkdownIt({
    html: false,
    // Off, as the note editor has it: linkify reads `README.md` and `main.rs` as web addresses.
    linkify: false,
    typographer: false,
  });
  const defaultValidate = md.validateLink.bind(md);
  md.validateLink = (url: string) => {
    if (defaultValidate(url)) return true;
    // Allow `file://` links through parsing so `markdownRenderer` can render
    // them as file chips when `codeRefs` is enabled and plain text otherwise.
    // eslint-disable-next-line no-control-regex
    const compact = url.replace(/[\u0000-\u001F\u007F\s]/g, '');
    return FILE_SCHEME_REGEX.test(compact) && fileRefFromHref(url) !== null;
  };
  addMathSyntax(md);
  return md;
}

const sharedMarkdownParser = createParser();

function formatSourceLines(map: [number, number] | null): string | undefined {
  return map ? `${map[0]}-${map[1]}` : undefined;
}

function headingLevel(tag: string): 1 | 2 | 3 | 4 | 5 | 6 {
  const parsed = Number(tag.slice(1));
  if (parsed >= 1 && parsed <= 6) return parsed as 1 | 2 | 3 | 4 | 5 | 6;
  return 1;
}

function parseTableAlign(token: MdToken): 'left' | 'center' | 'right' | undefined {
  const style = token.attrGet('style') ?? '';
  if (style.includes('text-align:center')) return 'center';
  if (style.includes('text-align:right')) return 'right';
  if (style.includes('text-align:left')) return 'left';
  return undefined;
}

function extractImageAlt(token: MdToken): string {
  if (!token.children?.length) return token.content;
  return token.children.map((child) => child.content).join('');
}

function parseInlineTokens(tokens: readonly MdToken[] | null): MdInlineNode[] {
  if (!tokens || tokens.length === 0) return [];
  const root: MdInlineNode[] = [];
  const stack: Array<{ list: MdInlineNode[]; closeType: string }> = [];

  const target = () => (stack.length > 0 ? stack[stack.length - 1]!.list : root);

  for (const token of tokens) {
    if (stack.length > 0 && token.type === stack[stack.length - 1]!.closeType) {
      stack.pop();
      continue;
    }

    switch (token.type) {
      case 'text':
        if (token.content) target().push({ type: 'text', text: token.content });
        break;
      case 'code_inline':
        target().push({ type: 'code_inline', code: token.content });
        break;
      case 'softbreak':
        target().push({ type: 'softbreak' });
        break;
      case 'hardbreak':
        target().push({ type: 'hardbreak' });
        break;
      case 'math_inline':
        target().push({ type: 'math_inline', latex: token.content, delimiter: token.markup || '$' });
        break;
      case 'strong_open': {
        const node: MdInlineNode = { type: 'strong', children: [] };
        target().push(node);
        stack.push({ list: node.children, closeType: 'strong_close' });
        break;
      }
      case 'em_open': {
        const node: MdInlineNode = { type: 'em', children: [] };
        target().push(node);
        stack.push({ list: node.children, closeType: 'em_close' });
        break;
      }
      case 's_open': {
        const node: MdInlineNode = { type: 's', children: [] };
        target().push(node);
        stack.push({ list: node.children, closeType: 's_close' });
        break;
      }
      case 'link_open': {
        const href = token.attrGet('href') ?? '';
        const title = token.attrGet('title') ?? undefined;
        const node: MdInlineNode = { type: 'link', href, title, children: [] };
        target().push(node);
        stack.push({ list: node.children, closeType: 'link_close' });
        break;
      }
      case 'image': {
        const src = token.attrGet('src') ?? '';
        const title = token.attrGet('title') ?? undefined;
        target().push({ type: 'image', src, alt: extractImageAlt(token), title });
        break;
      }
      default:
        if (token.content) target().push({ type: 'text', text: token.content });
        break;
    }
  }

  return root;
}

function inlinePlainText(nodes: readonly MdInlineNode[]): string {
  let out = '';
  for (const node of nodes) {
    switch (node.type) {
      case 'text':
        out += node.text;
        break;
      case 'code_inline':
        out += node.code;
        break;
      case 'softbreak':
      case 'hardbreak':
        out += '\n';
        break;
      case 'math_inline':
        out += `$${node.latex}$`;
        break;
      case 'strong':
      case 'em':
      case 's':
      case 'link':
        out += inlinePlainText(node.children);
        break;
      case 'image':
        out += node.alt;
        break;
    }
  }
  return out;
}

function detectCallout(children: MdBlockNode[]): {
  callout: CalloutAlertType;
  calloutMarker: string;
  leadOnlyMarker: boolean;
} | null {
  const first = children[0];
  if (first?.type !== 'paragraph') return null;
  const firstText = inlinePlainText(first.children);
  const match = ALERT_REGEX.exec(firstText);
  if (!match) return null;
  const callout = match[1]!.toUpperCase() as CalloutAlertType;
  const leadOnlyMarker = firstText.trim() === match[0].trim();

  // Strip the matched prefix from the first text leaf so the renderer can keep
  // it inside `.callout-marker-hidden` while showing the remaining body cleanly.
  const firstLeaf = first.children[0];
  if (firstLeaf?.type === 'text') {
    const leafMatch = ALERT_REGEX.exec(firstLeaf.text);
    if (leafMatch) {
      const rest = firstLeaf.text.slice(leafMatch[0].length);
      if (rest) {
        first.children[0] = { type: 'text', text: rest };
      } else {
        first.children.shift();
        if (first.children[0]?.type === 'softbreak') {
          first.children.shift();
        }
      }
      return { callout, calloutMarker: leafMatch[0], leadOnlyMarker };
    }
  }

  return { callout, calloutMarker: match[0], leadOnlyMarker };
}

function stripTaskCheckbox(blocks: MdBlockNode[]): boolean | undefined {
  const first = blocks[0];
  if (first?.type !== 'paragraph') return undefined;
  const firstInline = first.children[0];
  if (firstInline?.type !== 'text') return undefined;
  const match = TASK_PREFIX_REGEX.exec(firstInline.text);
  if (!match) return undefined;
  const checked = match[1]!.toLowerCase() === 'x';
  const rest = firstInline.text.slice(match[0].length);
  if (rest) {
    first.children[0] = { type: 'text', text: rest };
  } else {
    first.children.shift();
  }
  return checked;
}

function parseBlockRange(tokens: readonly MdToken[], start: number, end: number): MdBlockNode[] {
  const blocks: MdBlockNode[] = [];
  let i = start;

  const findClose = (openIndex: number, openType: string, closeType: string): number => {
    let depth = 0;
    for (let j = openIndex; j < end; j += 1) {
      const type = tokens[j]!.type;
      if (type === openType) depth += 1;
      else if (type === closeType) {
        depth -= 1;
        if (depth === 0) return j;
      }
    }
    return end - 1;
  };

  while (i < end) {
    const token = tokens[i]!;
    switch (token.type) {
      case 'paragraph_open': {
        const close = findClose(i, 'paragraph_open', 'paragraph_close');
        const inlineToken = tokens[i + 1]?.type === 'inline' ? tokens[i + 1] : null;
        blocks.push({
          type: 'paragraph',
          sourceLines: formatSourceLines(token.map),
          children: parseInlineTokens(inlineToken?.children ?? null),
        });
        i = close + 1;
        break;
      }
      case 'heading_open': {
        const close = findClose(i, 'heading_open', 'heading_close');
        const inlineToken = tokens[i + 1]?.type === 'inline' ? tokens[i + 1] : null;
        blocks.push({
          type: 'heading',
          level: headingLevel(token.tag),
          sourceLines: formatSourceLines(token.map),
          children: parseInlineTokens(inlineToken?.children ?? null),
        });
        i = close + 1;
        break;
      }
      case 'blockquote_open': {
        const close = findClose(i, 'blockquote_open', 'blockquote_close');
        const children = parseBlockRange(tokens, i + 1, close);
        const calloutInfo = detectCallout(children);
        blocks.push({
          type: 'blockquote',
          sourceLines: formatSourceLines(token.map),
          ...(calloutInfo ?? {}),
          children,
        });
        i = close + 1;
        break;
      }
      case 'bullet_list_open':
      case 'ordered_list_open': {
        const isOrdered = token.type === 'ordered_list_open';
        const close = findClose(
          i,
          token.type,
          isOrdered ? 'ordered_list_close' : 'bullet_list_close',
        );
        const items: MdListItem[] = [];
        let cursor = i + 1;
        while (cursor < close) {
          const itemToken = tokens[cursor]!;
          if (itemToken.type === 'list_item_open') {
            const itemClose = findClose(cursor, 'list_item_open', 'list_item_close');
            const children = parseBlockRange(tokens, cursor + 1, itemClose);
            const checked = !isOrdered ? stripTaskCheckbox(children) : undefined;
            items.push({
              sourceLines: formatSourceLines(itemToken.map),
              ...(checked !== undefined ? { checked } : {}),
              children,
            });
            cursor = itemClose + 1;
          } else {
            cursor += 1;
          }
        }
        if (isOrdered) {
          const rawStart = token.attrGet('start');
          const parsedStart = rawStart !== null ? Number(rawStart) : undefined;
          blocks.push({
            type: 'ordered_list',
            ...(parsedStart !== undefined && Number.isInteger(parsedStart) && parsedStart !== 1
              ? { start: parsedStart }
              : {}),
            items,
          });
        } else {
          const taskList = items.some((item) => item.checked !== undefined);
          blocks.push({ type: 'bullet_list', taskList, items });
        }
        i = close + 1;
        break;
      }
      case 'fence':
      case 'code_block': {
        const info = token.info.trim();
        const language = info ? info.split(/\s+/, 1)[0] ?? null : null;
        const code = token.content.endsWith('\n') ? token.content.slice(0, -1) : token.content;
        blocks.push({
          type: 'code_block',
          code,
          language,
          sourceLines: formatSourceLines(token.map),
        });
        i += 1;
        break;
      }
      case 'math_block': {
        blocks.push({
          type: 'math_block',
          latex: token.content,
          delimiter: token.markup || '$$',
          sourceLines: formatSourceLines(token.map),
        });
        i += 1;
        break;
      }
      case 'table_open': {
        const close = findClose(i, 'table_open', 'table_close');
        const head: MdTableRow[] = [];
        const body: MdTableRow[] = [];
        let section: 'head' | 'body' = 'body';
        let cursor = i + 1;
        while (cursor < close) {
          const current = tokens[cursor]!;
          if (current.type === 'thead_open') {
            section = 'head';
            cursor += 1;
          } else if (current.type === 'tbody_open') {
            section = 'body';
            cursor += 1;
          } else if (current.type === 'tr_open') {
            const trClose = findClose(cursor, 'tr_open', 'tr_close');
            const cells: MdTableCell[] = [];
            let cellCursor = cursor + 1;
            while (cellCursor < trClose) {
              const cellToken = tokens[cellCursor]!;
              if (cellToken.type === 'th_open' || cellToken.type === 'td_open') {
                const isHeader = cellToken.type === 'th_open';
                const cellClose = findClose(
                  cellCursor,
                  cellToken.type,
                  isHeader ? 'th_close' : 'td_close',
                );
                const inlineToken = tokens[cellCursor + 1]?.type === 'inline' ? tokens[cellCursor + 1] : null;
                cells.push({
                  header: isHeader,
                  align: parseTableAlign(cellToken),
                  children: parseInlineTokens(inlineToken?.children ?? null),
                });
                cellCursor = cellClose + 1;
              } else {
                cellCursor += 1;
              }
            }
            const row: MdTableRow = {
              sourceLines: formatSourceLines(current.map),
              cells,
            };
            if (section === 'head') head.push(row);
            else body.push(row);
            cursor = trClose + 1;
          } else {
            cursor += 1;
          }
        }
        blocks.push({ type: 'table', head, body });
        i = close + 1;
        break;
      }
      case 'hr': {
        blocks.push({ type: 'hr' });
        i += 1;
        break;
      }
      case 'html_block': {
        // Mirror markdown-it with `html: false`: never inject raw HTML; keep
        // non-empty block text as escaped prose.
        const literal = token.content.trimEnd();
        if (literal.length > 0) {
          blocks.push({
            type: 'paragraph',
            sourceLines: formatSourceLines(token.map),
            children: [{ type: 'text', text: literal }],
          });
        }
        i += 1;
        break;
      }
      default:
        i += 1;
        break;
    }
  }

  return blocks;
}

/** Parses Markdown text into a pure-React block AST (with TeX math, tables, task lists, and callouts). */
export function parseMarkdownBlocks(markdown: string): MdBlockNode[] {
  if (!markdown) return [];
  const tokens = sharedMarkdownParser.parse(markdown, {});
  return parseBlockRange(tokens, 0, tokens.length);
}

/** Count citation occurrences in reading order within a parsed block AST (skipping code & math). */
export function countCitationsInBlocks(
  blocks: readonly MdBlockNode[],
  marks: readonly number[],
  citationSet: ReadonlySet<number>,
): Map<number, number> {
  const counts = new Map<number, number>();
  if (marks.length === 0 || citationSet.size === 0) return counts;

  const visitInlines = (nodes: readonly MdInlineNode[]) => {
    for (const node of nodes) {
      if (node.type === 'text') {
        for (const found of findReplyMarks(node.text, marks)) {
          if (citationSet.has(found.number)) {
            counts.set(found.number, (counts.get(found.number) ?? 0) + 1);
          }
        }
      } else if (node.type === 'strong' || node.type === 'em' || node.type === 's' || node.type === 'link') {
        visitInlines(node.children);
      }
    }
  };

  const visitBlocks = (nodes: readonly MdBlockNode[]) => {
    for (const node of nodes) {
      switch (node.type) {
        case 'paragraph':
        case 'heading':
          visitInlines(node.children);
          break;
        case 'blockquote':
          visitBlocks(node.children);
          break;
        case 'bullet_list':
        case 'ordered_list':
          for (const item of node.items) visitBlocks(item.children);
          break;
        case 'table':
          for (const row of node.head) {
            for (const cell of row.cells) visitInlines(cell.children);
          }
          for (const row of node.body) {
            for (const cell of row.cells) visitInlines(cell.children);
          }
          break;
        case 'code_block':
        case 'math_block':
        case 'hr':
          break;
      }
    }
  };

  visitBlocks(blocks);
  return counts;
}

function comparableUnit(unit: string): string {
  if (!WORD_CHARACTER.test(unit)) return '';
  const lower = unit.toLowerCase();
  return lower.length === 1 ? lower : unit;
}

function comparable(sentence: string): string {
  let out = '';
  for (let i = 0; i < sentence.length; i += 1) {
    out += comparableUnit(sentence[i] ?? '');
  }
  return out;
}

interface ComparablePos {
  chunkIndex: number;
  charOffset: number;
}

/**
 * Matches verified claim sentences across all parsed Markdown chunks using the
 * exact letter/digit-only reading-order algorithm from `extensions/claimMarks.ts`.
 * Returns a per-chunk list of non-code text offset spans to highlight.
 */
export function matchClaimsAcrossChunks(
  chunks: readonly (readonly MdBlockNode[])[],
  claims: readonly ClaimMark[],
): BlockClaimSpan[][] {
  const result: BlockClaimSpan[][] = chunks.map(() => []);
  if (claims.length === 0) return result;

  let text = '';
  const positions: ComparablePos[] = [];

  for (let chunkIndex = 0; chunkIndex < chunks.length; chunkIndex += 1) {
    let charCursor = 0;

    const visitInlines = (nodes: readonly MdInlineNode[]) => {
      for (const node of nodes) {
        if (node.type === 'text') {
          for (let i = 0; i < node.text.length; i += 1) {
            const unit = comparableUnit(node.text[i] ?? '');
            if (unit) {
              text += unit;
              positions.push({ chunkIndex, charOffset: charCursor + i });
            }
          }
          charCursor += node.text.length;
        } else if (node.type === 'math_inline') {
          const source = `$${node.latex}$`;
          for (let i = 0; i < source.length; i += 1) {
            const unit = comparableUnit(source[i] ?? '');
            if (unit) {
              text += unit;
              positions.push({ chunkIndex, charOffset: charCursor });
            }
          }
          charCursor += 1;
        } else if (node.type === 'strong' || node.type === 'em' || node.type === 's' || node.type === 'link') {
          visitInlines(node.children);
        }
      }
    };

    const visitBlocks = (nodes: readonly MdBlockNode[]) => {
      for (const node of nodes) {
        switch (node.type) {
          case 'paragraph':
          case 'heading':
            visitInlines(node.children);
            break;
          case 'blockquote':
            visitBlocks(node.children);
            break;
          case 'bullet_list':
          case 'ordered_list':
            for (const item of node.items) visitBlocks(item.children);
            break;
          case 'table':
            for (const row of node.head) {
              for (const cell of row.cells) visitInlines(cell.children);
            }
            for (const row of node.body) {
              for (const cell of row.cells) visitInlines(cell.children);
            }
            break;
          case 'code_block':
          case 'math_block':
          case 'hr':
            break;
        }
      }
    };

    visitBlocks(chunks[chunkIndex]!);
  }

  let cursor = 0;
  claims.forEach((claim, claimIndex) => {
    const needle = comparable(claim.sentence);
    if (needle.length < MIN_COMPARABLE_LENGTH) return;
    let at = text.indexOf(needle, cursor);
    if (at === -1) at = text.indexOf(needle);
    if (at === -1) return;
    const endIdx = at + needle.length - 1;
    cursor = at + needle.length;

    // Group matched positions by chunk so multi-block claims highlight cleanly
    // in every chunk they touch.
    let segStart = positions[at]!;
    let segEnd = segStart;
    for (let i = at + 1; i <= endIdx; i += 1) {
      const pos = positions[i]!;
      if (pos.chunkIndex !== segStart.chunkIndex) {
        result[segStart.chunkIndex]!.push({
          start: segStart.charOffset,
          end: segEnd.charOffset + 1,
          claimIndex,
          verdict: claim.verdict,
        });
        segStart = pos;
      }
      segEnd = pos;
    }
    result[segStart.chunkIndex]!.push({
      start: segStart.charOffset,
      end: segEnd.charOffset + 1,
      claimIndex,
      verdict: claim.verdict,
    });
  });

  for (const spans of result) {
    spans.sort((a, b) => a.start - b.start);
  }
  return result;
}
