import { Fragment, memo, type ReactNode } from 'react';

import {
  FILE_MARK,
  fileLabel,
  findReplyMarks,
  markIndex,
  QUOTE_END,
  QUOTE_START,
  type FileTarget,
} from '@/utils/chat/replyPieces';

import { ChatFigureView } from './chatFigureView';
import { MarkdownCodeBlock } from './codeHighlight';
import { MathView } from './mathView';
import { fileRefFromHref, type LineRange } from '../extensions/fileRefs';

import type { BlockClaimSpan, MdBlockNode, MdInlineNode, MdTableRow } from './markdownParser';
import type { CalloutAlertType } from '../extensions/calloutAlerts';
import type { ChatFigure } from '../extensions/chatImage';
import type { ClaimMark } from '../extensions/claimMarks';

const ALERT_TITLES: Record<CalloutAlertType, string> = {
  NOTE: 'Note',
  TIP: 'Tip',
  IMPORTANT: 'Important',
  WARNING: 'Warning',
  CAUTION: 'Caution',
};

const VERDICT_CLASS: Record<ClaimMark['verdict'], string> = {
  supported: 'claim claim-supported',
  contradicted: 'claim claim-contradicted',
  unsupported: 'claim claim-unsupported',
  unverified: 'claim claim-unverified',
};

const QUOTE_OR_WIKILINK_OR_MARK = /[\uE00E\uE00F]|\uE000[\uE001-\uE00A]+\uE00B|\[\[([^\]]+)\]\]/g;
const QUOTE_OR_MARK = /[\uE00E\uE00F]|\uE000[\uE001-\uE00A]+\uE00B/g;

const ALLOWED_SCHEME = /^(https?|mailto|tel):/i;
const ANY_SCHEME = /^[a-z][a-z0-9+.-]*:/i;

function isSafeHref(href: string, allowFileLinks: boolean): boolean {
  // eslint-disable-next-line no-control-regex
  const compact = href.replace(/[\u0000-\u001F\u007F\s]/g, '');
  if (!compact) return false;
  if (/^file:/i.test(compact)) return allowFileLinks && fileRefFromHref(href) !== null;
  if (ANY_SCHEME.test(compact)) return ALLOWED_SCHEME.test(compact);
  return true;
}

function isSafeImageSrc(src: string): boolean {
  // eslint-disable-next-line no-control-regex
  const compact = src.replace(/[\u0000-\u001F\u007F\s]/g, '');
  if (/^(javascript|vbscript):/i.test(compact)) return false;
  if (/^data:/i.test(compact)) return /^data:image\//i.test(compact);
  return true;
}

function CalloutIcon({ type }: { type: CalloutAlertType }) {
  switch (type) {
    case 'NOTE':
      return (
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <circle cx="8" cy="8" r="6.5" />
          <line x1="8" y1="7" x2="8" y2="11.5" />
          <circle cx="8" cy="4.5" r="0.75" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'TIP':
      return (
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M6 12.5h4M6.5 14h3" />
          <path d="M8 2a4.5 4.5 0 0 0-3 7.85v1.4a.75.75 0 0 0 .75.75h4.5a.75.75 0 0 0 .75-.75v-1.4A4.5 4.5 0 0 0 8 2z" />
        </svg>
      );
    case 'IMPORTANT':
      return (
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M8 1.5c-2 2.5-3.5 4.5-3.5 7a3.5 3.5 0 0 0 7 0c0-1.5-.5-2.8-1.5-4-.5 2-1.5 2.5-2 2.5.5-1.5.5-3.5 0-5.5z" />
        </svg>
      );
    case 'WARNING':
      return (
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M7.13 2.67a1 1 0 0 1 1.74 0l5.5 9.5A1 1 0 0 1 13.5 13.5H2.5a1 1 0 0 1-.87-1.33l5.5-9.5z" />
          <line x1="8" y1="6" x2="8" y2="9.5" />
          <circle cx="8" cy="11.5" r="0.6" fill="currentColor" stroke="none" />
        </svg>
      );
    case 'CAUTION':
      return (
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <polygon points="5.2 2 10.8 2 14 5.2 14 10.8 10.8 14 5.2 14 2 10.8 2 5.2" />
          <line x1="8" y1="5.5" x2="8" y2="9" />
          <circle cx="8" cy="11" r="0.6" fill="currentColor" stroke="none" />
        </svg>
      );
  }
}

function codeRefChipProps(path: string, lines: LineRange | null, revision?: FileTarget['revision']) {
  const said = lines
    ? lines.startLine === lines.endLine
      ? `line ${lines.startLine}`
      : `lines ${lines.startLine}–${lines.endLine}`
    : null;
  return {
    className: 'code-ref-chip',
    'data-code-ref': path,
    'data-code-ref-start': lines ? String(lines.startLine) : undefined,
    'data-code-ref-end': lines ? String(lines.endLine) : undefined,
    'data-code-ref-revision': revision ? JSON.stringify(revision) : undefined,
    role: 'button' as const,
    tabIndex: 0,
    'aria-label': said ? `Open ${path}, ${said}` : `Open ${path}`,
  };
}

interface RenderContext {
  onWikilinkClick?: (title: string) => void;
  citationSet: ReadonlySet<number>;
  marks: readonly number[];
  citationCursor: Map<number, number>;
  showEvidence: boolean;
  claimsActivatable: boolean;
  claimSpans: readonly BlockClaimSpan[];
  charCursor: number;
  codeRefs: boolean;
  files: readonly FileTarget[];
  streaming: boolean;
  diagrams: boolean;
  sourceLines: boolean;
  images?: readonly ChatFigure[];
  onOpenFigure: (_figure: ChatFigure) => void;
  suspendLastCodeBlock: boolean;
  lastCodeBlockRef: MdBlockNode | null;
}

function renderInlineCode(code: string, files: readonly FileTarget[]): ReactNode {
  if (files.length === 0 || !code.includes('\uE00C')) {
    return <code>{code}</code>;
  }
  const parts: ReactNode[] = [];
  let cursor = 0;
  let keyCounter = 0;
  for (const match of code.matchAll(FILE_MARK)) {
    const file = files[markIndex(match[1])];
    if (!file) continue;
    const markStart = match.index ?? 0;
    const labelStart = markStart + match[0].length;
    const label = fileLabel(file);
    const labelEnd = labelStart + label.length;
    if (markStart > cursor) parts.push(code.slice(cursor, markStart));
    parts.push(
      <span key={`fm-${keyCounter}`} className="citation-hidden" aria-hidden="true">
        {match[0]}
      </span>,
    );
    const labelSlice = code.slice(labelStart, labelEnd);
    const lines = file.lines ? { startLine: file.lines.first, endLine: file.lines.last } : null;
    parts.push(
      <span key={`fc-${keyCounter}`} {...codeRefChipProps(file.name, lines, file.revision)}>
        {labelSlice}
      </span>,
    );
    keyCounter += 1;
    cursor = labelEnd;
  }
  if (cursor === 0) return <code>{code}</code>;
  if (cursor < code.length) parts.push(code.slice(cursor));
  return <code>{parts}</code>;
}

function renderPlainTextSegment(segment: string, ctx: RenderContext, keyPrefix: string): ReactNode[] {
  if (!segment) return [];
  const pattern = ctx.onWikilinkClick ? QUOTE_OR_WIKILINK_OR_MARK : QUOTE_OR_MARK;
  pattern.lastIndex = 0;
  const out: ReactNode[] = [];
  let cursor = 0;
  let tokenIndex = 0;

  let match: RegExpExecArray | null;
  while ((match = pattern.exec(segment)) !== null) {
    const matched = match[0];
    const start = match.index;
    if (start > cursor) {
      out.push(segment.slice(cursor, start));
    }

    if (matched === QUOTE_START || matched === QUOTE_END) {
      const opening = matched === QUOTE_START;
      out.push(
        <span key={`${keyPrefix}-q-${tokenIndex}`} className="cite-quote">
          {opening ? '\u201c' : '\u201d'}
        </span>,
      );
      out.push(
        <span key={`${keyPrefix}-qh-${tokenIndex}`} className="citation-hidden" aria-hidden="true">
          {matched}
        </span>,
      );
    } else if (matched.startsWith('\uE000')) {
      const [found] = findReplyMarks(matched, ctx.marks);
      if (!found) {
        out.push(matched);
      } else if (!ctx.citationSet.has(found.number)) {
        out.push(<span key={`${keyPrefix}-u-${tokenIndex}`}>[{found.number}]</span>);
        out.push(
          <span key={`${keyPrefix}-uh-${tokenIndex}`} className="citation-hidden" aria-hidden="true">
            {matched}
          </span>,
        );
      } else {
        const at = ctx.citationCursor.get(found.number) ?? 0;
        ctx.citationCursor.set(found.number, at + 1);
        if (ctx.showEvidence) {
          out.push(
            <span
              key={`${keyPrefix}-c-${tokenIndex}`}
              className="cite-chip"
              data-cite={String(found.number)}
              data-cite-at={String(at)}
              role="button"
              tabIndex={0}
              aria-label={`Citation ${found.number}`}
            >
              {matched}
            </span>,
          );
        } else {
          out.push(
            <span key={`${keyPrefix}-ch-${tokenIndex}`} className="citation-hidden" aria-hidden="true">
              {matched}
            </span>,
          );
        }
      }
    } else if (match[1] !== undefined && ctx.onWikilinkClick) {
      const title = match[1];
      const onWikilinkClick = ctx.onWikilinkClick;
      out.push(
        <span
          key={`${keyPrefix}-w-${tokenIndex}`}
          data-wikilink-decoration={title}
          className="cursor-pointer font-medium text-[hsl(var(--accent))] hover:underline"
          onClick={() => onWikilinkClick(title)}
        >
          {matched}
        </span>,
      );
    } else {
      out.push(matched);
    }

    tokenIndex += 1;
    cursor = start + matched.length;
  }

  if (cursor < segment.length) {
    out.push(segment.slice(cursor));
  }
  return out;
}

function renderTextWithClaims(text: string, ctx: RenderContext, keyPrefix: string): ReactNode[] {
  const startOffset = ctx.charCursor;
  const endOffset = startOffset + text.length;
  ctx.charCursor = endOffset;

  if (!ctx.showEvidence || ctx.claimSpans.length === 0) {
    return renderPlainTextSegment(text, ctx, keyPrefix);
  }

  const overlapping = ctx.claimSpans.filter((span) => span.end > startOffset && span.start < endOffset);
  if (overlapping.length === 0) {
    return renderPlainTextSegment(text, ctx, keyPrefix);
  }

  const out: ReactNode[] = [];
  let localCursor = 0;
  overlapping.forEach((span, idx) => {
    const sliceStart = Math.max(localCursor, span.start - startOffset);
    const sliceEnd = Math.min(text.length, span.end - startOffset);
    if (sliceStart > localCursor) {
      out.push(...renderPlainTextSegment(text.slice(localCursor, sliceStart), ctx, `${keyPrefix}-pre-${idx}`));
    }
    if (sliceEnd > sliceStart) {
      const inner = renderPlainTextSegment(text.slice(sliceStart, sliceEnd), ctx, `${keyPrefix}-cl-${idx}`);
      out.push(
        <span
          key={`${keyPrefix}-claim-${span.claimIndex}-${idx}`}
          className={VERDICT_CLASS[span.verdict]}
          data-claim={String(span.claimIndex)}
          role={ctx.claimsActivatable ? 'button' : undefined}
          tabIndex={ctx.claimsActivatable ? 0 : undefined}
        >
          {inner}
        </span>,
      );
      localCursor = sliceEnd;
    }
  });

  if (localCursor < text.length) {
    out.push(...renderPlainTextSegment(text.slice(localCursor), ctx, `${keyPrefix}-post`));
  }
  return out;
}

function renderInlines(nodes: readonly MdInlineNode[], ctx: RenderContext, keyPrefix: string): ReactNode[] {
  const out: ReactNode[] = [];

  nodes.forEach((node, index) => {
    const key = `${keyPrefix}-${index}`;
    switch (node.type) {
      case 'text':
        out.push(...renderTextWithClaims(node.text, ctx, key));
        break;
      case 'code_inline':
        out.push(<Fragment key={key}>{renderInlineCode(node.code, ctx.files)}</Fragment>);
        break;
      case 'softbreak':
        out.push('\n');
        break;
      case 'hardbreak':
        out.push(<br key={key} />);
        break;
      case 'math_inline': {
        const offset = ctx.charCursor;
        ctx.charCursor += 1;
        const claim = ctx.showEvidence
          ? ctx.claimSpans.find((span) => span.start <= offset && span.end > offset)
          : undefined;
        const mathNode = <MathView key={key} latex={node.latex} delimiter={node.delimiter} displayMode={false} />;
        if (claim) {
          out.push(
            <span
              key={`${key}-claim`}
              className={VERDICT_CLASS[claim.verdict]}
              data-claim={String(claim.claimIndex)}
              role={ctx.claimsActivatable ? 'button' : undefined}
              tabIndex={ctx.claimsActivatable ? 0 : undefined}
            >
              {mathNode}
            </span>,
          );
        } else {
          out.push(mathNode);
        }
        break;
      }
      case 'strong':
        out.push(<strong key={key}>{renderInlines(node.children, ctx, key)}</strong>);
        break;
      case 'em':
        out.push(<em key={key}>{renderInlines(node.children, ctx, key)}</em>);
        break;
      case 's':
        out.push(<s key={key}>{renderInlines(node.children, ctx, key)}</s>);
        break;
      case 'link': {
        const children = renderInlines(node.children, ctx, key);
        if (!isSafeHref(node.href, ctx.codeRefs)) {
          out.push(<Fragment key={key}>{children}</Fragment>);
          break;
        }
        const fileRef = ctx.codeRefs ? fileRefFromHref(node.href) : null;
        if (fileRef) {
          out.push(
            <a
              key={key}
              href={node.href}
              title={node.title}
              target="_blank"
              rel="noopener noreferrer"
              {...codeRefChipProps(fileRef.path, fileRef.lines)}
            >
              {children}
            </a>,
          );
        } else {
          out.push(
            <a
              key={key}
              href={node.href}
              title={node.title}
              target="_blank"
              rel="noopener noreferrer"
              className="text-[hsl(var(--accent))] underline transition-colors duration-fast hover:text-[hsl(var(--accent-hover))]"
            >
              {children}
            </a>,
          );
        }
        break;
      }
      case 'image': {
        if (ctx.images !== undefined) {
          out.push(
            <ChatFigureView
              key={key}
              src={node.src}
              alt={node.alt}
              figures={ctx.images}
              pending={ctx.streaming}
              citationsVisible={ctx.showEvidence}
              onOpen={ctx.onOpenFigure}
            />,
          );
        } else if (isSafeImageSrc(node.src)) {
          out.push(
            <img
              key={key}
              src={node.src}
              alt={node.alt}
              title={node.title}
              loading="lazy"
              decoding="async"
            />,
          );
        } else if (node.alt) {
          out.push(node.alt);
        }
        break;
      }
    }
  });

  return out;
}

function renderTableRows(rows: readonly MdTableRow[], ctx: RenderContext, keyPrefix: string): ReactNode[] {
  return rows.map((row, rowIndex) => (
    <tr key={`${keyPrefix}-r-${rowIndex}`} data-source-lines={ctx.sourceLines ? row.sourceLines : undefined}>
      {row.cells.map((cell, cellIndex) => {
        const style = cell.align ? { textAlign: cell.align } : undefined;
        const content = renderInlines(cell.children, ctx, `${keyPrefix}-r-${rowIndex}-c-${cellIndex}`);
        return cell.header ? (
          <th key={cellIndex} style={style}>
            {content}
          </th>
        ) : (
          <td key={cellIndex} style={style}>
            {content}
          </td>
        );
      })}
    </tr>
  ));
}

function findLastCodeBlock(nodes: readonly MdBlockNode[]): MdBlockNode | null {
  let last: MdBlockNode | null = null;
  const walk = (list: readonly MdBlockNode[]) => {
    for (const node of list) {
      if (node.type === 'code_block') last = node;
      else if (node.type === 'blockquote') walk(node.children);
      else if (node.type === 'bullet_list' || node.type === 'ordered_list') {
        for (const item of node.items) walk(item.children);
      }
    }
  };
  walk(nodes);
  return last;
}

function renderBlocks(nodes: readonly MdBlockNode[], ctx: RenderContext, keyPrefix: string): ReactNode[] {
  return nodes.map((node, index) => {
    const key = `${keyPrefix}-${index}`;
    switch (node.type) {
      case 'paragraph':
        return (
          <p key={key} data-source-lines={ctx.sourceLines ? node.sourceLines : undefined}>
            {renderInlines(node.children, ctx, key)}
          </p>
        );
      case 'heading': {
        const Tag = `h${node.level}` as const;
        return (
          <Tag key={key} data-source-lines={ctx.sourceLines ? node.sourceLines : undefined}>
            {renderInlines(node.children, ctx, key)}
          </Tag>
        );
      }
      case 'blockquote': {
        if (!node.callout) {
          return (
            <blockquote key={key} data-source-lines={ctx.sourceLines ? node.sourceLines : undefined}>
              {renderBlocks(node.children, ctx, key)}
            </blockquote>
          );
        }
        const calloutType = node.callout;
        const lower = calloutType.toLowerCase();
        return (
          <blockquote
            key={key}
            className={`callout-alert callout-${lower}`}
            data-callout-type={lower}
            data-source-lines={ctx.sourceLines ? node.sourceLines : undefined}
          >
            <div className="callout-header" aria-label={ALERT_TITLES[calloutType]}>
              <span className="callout-icon">
                <CalloutIcon type={calloutType} />
              </span>
              <span className="callout-title">{ALERT_TITLES[calloutType]}</span>
            </div>
            {node.children.map((child, childIndex) => {
              const childKey = `${key}-c-${childIndex}`;
              if (childIndex === 0 && child.type === 'paragraph') {
                return (
                  <p
                    key={childKey}
                    className={node.leadOnlyMarker ? 'callout-lead-empty' : undefined}
                    data-source-lines={ctx.sourceLines ? child.sourceLines : undefined}
                  >
                    {node.calloutMarker ? (
                      <span className="callout-marker-hidden">{node.calloutMarker}</span>
                    ) : null}
                    {renderInlines(child.children, ctx, childKey)}
                  </p>
                );
              }
              return (
                <Fragment key={childKey}>
                  {renderBlocks([child], ctx, childKey)}
                </Fragment>
              );
            })}
          </blockquote>
        );
      }
      case 'bullet_list':
        return (
          <ul key={key} data-type={node.taskList ? 'taskList' : undefined}>
            {node.items.map((item, itemIndex) => {
              const itemKey = `${key}-li-${itemIndex}`;
              if (node.taskList && item.checked !== undefined) {
                return (
                  <li
                    key={itemKey}
                    data-type="taskItem"
                    data-checked={item.checked ? 'true' : 'false'}
                    data-source-lines={ctx.sourceLines ? item.sourceLines : undefined}
                  >
                    <label>
                      <input type="checkbox" aria-label="Done" checked={item.checked} readOnly />
                    </label>
                    <div>{renderBlocks(item.children, ctx, itemKey)}</div>
                  </li>
                );
              }
              return (
                <li key={itemKey} data-source-lines={ctx.sourceLines ? item.sourceLines : undefined}>
                  {renderBlocks(item.children, ctx, itemKey)}
                </li>
              );
            })}
          </ul>
        );
      case 'ordered_list':
        return (
          <ol key={key} start={node.start}>
            {node.items.map((item, itemIndex) => {
              const itemKey = `${key}-li-${itemIndex}`;
              return (
                <li key={itemKey} data-source-lines={ctx.sourceLines ? item.sourceLines : undefined}>
                  {renderBlocks(item.children, ctx, itemKey)}
                </li>
              );
            })}
          </ol>
        );
      case 'code_block':
        return (
          <MarkdownCodeBlock
            key={key}
            code={node.code}
            language={node.language}
            sourceLines={ctx.sourceLines ? node.sourceLines : undefined}
            diagrams={ctx.diagrams}
            streamingSuspended={ctx.suspendLastCodeBlock && node === ctx.lastCodeBlockRef}
          />
        );
      case 'math_block':
        return <MathView key={key} latex={node.latex} delimiter={node.delimiter} displayMode />;
      case 'table':
        return (
          <table key={key}>
            {node.head.length > 0 ? <thead>{renderTableRows(node.head, ctx, `${key}-h`)}</thead> : null}
            {node.body.length > 0 ? <tbody>{renderTableRows(node.body, ctx, `${key}-b`)}</tbody> : null}
          </table>
        );
      case 'hr':
        return <hr key={key} />;
    }
  });
}

export interface MarkdownChunkViewProps {
  blocks: readonly MdBlockNode[];
  onWikilinkClick?: (title: string) => void;
  citationSet: ReadonlySet<number>;
  marks: readonly number[];
  /** Highest citation mark index referenced inside this chunk, or -1 if none. */
  maxMarkIndex: number;
  citationOffsets: ReadonlyMap<number, number>;
  showEvidence: boolean;
  claimsActivatable: boolean;
  claimSpans: readonly BlockClaimSpan[];
  codeRefs: boolean;
  files: readonly FileTarget[];
  /** Highest file mark index referenced inside this chunk, or -1 if none. */
  maxFileIndex: number;
  streaming: boolean;
  diagrams: boolean;
  sourceLines: boolean;
  images?: readonly ChatFigure[];
  onOpenFigure: (_figure: ChatFigure) => void;
  suspendLastCodeBlock: boolean;
}

function sameMarksPrefix(
  a: readonly number[],
  b: readonly number[],
  maxIndex: number,
): boolean {
  if (maxIndex < 0) return true;
  if (a === b) return true;
  const limit = maxIndex + 1;
  if (a.length < limit || b.length < limit) {
    if (a.length !== b.length) return false;
  }
  const bound = Math.min(limit, a.length, b.length);
  for (let i = 0; i < bound; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function sameRevision(a: FileTarget['revision'], b: FileTarget['revision']): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (a.at !== b.at || a.path !== b.path) return false;
  if (a.at === 'inSnapshot' && b.at === 'inSnapshot') {
    return a.snapshotId === b.snapshotId && a.side === b.side;
  }
  if (a.at === 'atCommit' && b.at === 'atCommit') {
    return a.commit === b.commit;
  }
  return false;
}

function sameFilesPrefix(
  a: readonly FileTarget[],
  b: readonly FileTarget[],
  maxIndex: number,
): boolean {
  if (maxIndex < 0) return true;
  if (a === b) return true;
  const limit = maxIndex + 1;
  if (a.length < limit || b.length < limit) {
    if (a.length !== b.length) return false;
  }
  const bound = Math.min(limit, a.length, b.length);
  for (let i = 0; i < bound; i += 1) {
    const left = a[i];
    const right = b[i];
    if (left === right) continue;
    if (!left || !right) return false;
    if (fileLabel(left) !== fileLabel(right)) return false;
    if (!sameRevision(left.revision, right.revision)) return false;
  }
  return true;
}

function sameOffsetMap(a: ReadonlyMap<number, number>, b: ReadonlyMap<number, number>): boolean {
  if (a === b) return true;
  if (a.size !== b.size) return false;
  for (const [key, value] of a) {
    if (b.get(key) !== value) return false;
  }
  return true;
}

function sameClaimSpans(a: readonly BlockClaimSpan[], b: readonly BlockClaimSpan[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const left = a[i]!;
    const right = b[i]!;
    if (
      left.start !== right.start
      || left.end !== right.end
      || left.claimIndex !== right.claimIndex
      || left.verdict !== right.verdict
    ) {
      return false;
    }
  }
  return true;
}

/**
 * Memoized pure-React renderer for one top-level Markdown chunk. Settled chunks
 * skip re-renders while tokens stream into the trailing chunk and stay mounted
 * with the same key when `streaming` transitions from `true` to `false`.
 */
export const MarkdownChunkView = memo((props: MarkdownChunkViewProps) => {
  const ctx: RenderContext = {
    onWikilinkClick: props.onWikilinkClick,
    citationSet: props.citationSet,
    marks: props.marks,
    citationCursor: new Map(props.citationOffsets),
    showEvidence: props.showEvidence,
    claimsActivatable: props.claimsActivatable,
    claimSpans: props.claimSpans,
    charCursor: 0,
    codeRefs: props.codeRefs,
    files: props.files,
    streaming: props.streaming,
    diagrams: props.diagrams,
    sourceLines: props.sourceLines,
    images: props.images,
    onOpenFigure: props.onOpenFigure,
    suspendLastCodeBlock: props.suspendLastCodeBlock,
    lastCodeBlockRef: props.suspendLastCodeBlock ? findLastCodeBlock(props.blocks) : null,
  };

  return <>{renderBlocks(props.blocks, ctx, 'b')}</>;
}, (prev, next) => (
  prev.blocks === next.blocks
  && prev.onWikilinkClick === next.onWikilinkClick
  && prev.citationSet === next.citationSet
  && prev.showEvidence === next.showEvidence
  && prev.claimsActivatable === next.claimsActivatable
  && prev.codeRefs === next.codeRefs
  && prev.streaming === next.streaming
  && prev.diagrams === next.diagrams
  && prev.sourceLines === next.sourceLines
  && prev.images === next.images
  && prev.onOpenFigure === next.onOpenFigure
  && prev.suspendLastCodeBlock === next.suspendLastCodeBlock
  && prev.maxMarkIndex === next.maxMarkIndex
  && prev.maxFileIndex === next.maxFileIndex
  && sameMarksPrefix(prev.marks, next.marks, next.maxMarkIndex)
  && sameFilesPrefix(prev.files, next.files, next.maxFileIndex)
  && sameOffsetMap(prev.citationOffsets, next.citationOffsets)
  && sameClaimSpans(prev.claimSpans, next.claimSpans)
));

MarkdownChunkView.displayName = 'MarkdownChunkView';
