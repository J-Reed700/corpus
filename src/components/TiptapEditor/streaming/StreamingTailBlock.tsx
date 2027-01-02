import { Fragment, memo, type ReactNode } from 'react';

import {
  MARK,
  markIndex,
  QUOTE_END,
  QUOTE_START,
} from '@/utils/chat/replyPieces';
import { openExternalUrl } from '@/utils/ui/openExternalUrl';

const FENCE_OPEN_RE = /^ {0,3}(`{3,}|~{3,})([^\n]*)$/;
const FENCE_CLOSE_RE = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;
const HEADING_RE = /^(#{1,4})[ \t]+(.+)$/;
const UNORDERED_LIST_ITEM_RE = /^ {0,3}[-*+][ \t]+(.+)$/;
const ORDERED_LIST_ITEM_RE = /^ {0,3}(\d+)[.)][ \t]+(.+)$/;
const BLOCKQUOTE_LINE_RE = /^ {0,3}>[ \t]?(.*)$/;
const HR_RE = /^ {0,3}(?:---+|\*\*\*+|___+)[ \t]*$/;

// Patterns that require full ProseMirror extensions (math, images, tables,
// callouts, wikilinks, task checkboxes, or code-ref file marks).
const RICH_TAIL_RE =
  /(?:\$|\\\(|\\\[|!\[|\[\[|\uE00C|^[ \t]*\||^[ \t]*>[ \t]*\[!(?:NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]|^[ \t]*[-*+][ \t]+\[[ xX]\])/m;

const SAFE_LINK_SCHEME_RE = /^(?:https?:|mailto:)/i;

/**
 * Returns true when `tail` can be rendered by the lightweight pure-React
 * streaming renderer at 60/120fps without mounting or running ProseMirror on
 * every token frame. Falls back to `TiptapViewerCore` for rich blocks (math,
 * images, tables, callouts, wikilinks, task lists, code refs, claims, or
 * already-closed Mermaid fences).
 */
export function canRenderLightweightTail(
  tail: string,
  options: { codeRefs?: boolean; hasClaims?: boolean; diagrams?: boolean },
): boolean {
  if (!tail) return true;
  if (options.hasClaims) return false;
  if (RICH_TAIL_RE.test(tail)) return false;
  if (options.codeRefs && tail.includes('](')) return false;

  // A closed mermaid fence should be rendered by MermaidFigure immediately;
  // an unclosed mermaid fence stays as plain code while streaming.
  if (options.diagrams !== false && tail.includes('mermaid')) {
    const parsedFence = parseSingleFence(tail);
    if (parsedFence?.closed && parsedFence.language.toLowerCase() === 'mermaid') {
      return false;
    }
  }
  return true;
}

interface ParsedFence {
  language: string;
  code: string;
  closed: boolean;
}

function parseSingleFence(text: string): ParsedFence | null {
  const lines = text.split('\n');
  const open = FENCE_OPEN_RE.exec(lines[0] ?? '');
  if (!open) return null;
  const marker = open[1]!;
  const fenceChar = marker[0]!;
  const fenceLen = marker.length;
  const info = (open[2] ?? '').trim();
  if (fenceChar === '`' && info.includes('`')) return null;
  const language = info.split(/[\s,{]/, 1)[0] ?? '';

  const bodyLines: string[] = [];
  let closed = false;
  for (let i = 1; i < lines.length; i += 1) {
    const line = lines[i]!;
    if (!closed) {
      const closeMatch = FENCE_CLOSE_RE.exec(line)?.[1];
      if (closeMatch?.[0] === fenceChar && closeMatch.length >= fenceLen) {
        closed = true;
        continue;
      }
      bodyLines.push(line);
    } else if (line.trim().length > 0) {
      // Extra content after the closing fence — let block parser handle it.
      return null;
    }
  }
  return { language, code: bodyLines.join('\n'), closed };
}

interface InlineContext {
  citationSet: ReadonlySet<number>;
  marks: readonly number[];
  showEvidence: boolean;
}

// Single combined inline token regex (marks, quotes, inline code, bold, italic,
// strikethrough, and markdown links).
const INLINE_TOKEN_RE =
  /(\uE000[\uE001-\uE00A]+\uE00B|\uE00C[\uE001-\uE00A]+\uE00D|\uE00E|\uE00F|`[^`\n]+`|\*\*[^*\n]+\*\*|~~[^~\n]+~~|\*[^*\n]+\*|\[[^\]\n]+\]\([^)\n]+\))/g;

function renderInline(text: string, ctx: InlineContext, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let tokenIdx = 0;

  INLINE_TOKEN_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = INLINE_TOKEN_RE.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    const key = `${keyPrefix}-${tokenIdx}`;
    tokenIdx += 1;

    if (token === QUOTE_START) {
      nodes.push(<span key={key} className="cite-quote">“</span>);
    } else if (token === QUOTE_END) {
      nodes.push(<span key={key} className="cite-quote">”</span>);
    } else if (token.startsWith('\uE000')) {
      MARK.lastIndex = 0;
      const m = MARK.exec(token);
      const number = m ? ctx.marks[markIndex(m[1])] : undefined;
      if (number !== undefined) {
        if (ctx.citationSet.has(number)) {
          if (ctx.showEvidence) {
            nodes.push(
              <span
                key={key}
                className="cite-chip"
                data-cite={String(number)}
                role="button"
                tabIndex={0}
                aria-label={`Citation ${number}`}
              >
                {number}
              </span>,
            );
          }
        } else {
          nodes.push(<span key={key}>[{number}]</span>);
        }
      }
    } else if (token.startsWith('\uE00C')) {
      // Strip private-use file marker prefix if present.
    } else if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(<code key={key}>{token.slice(1, -1)}</code>);
    } else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(<strong key={key}>{renderInline(token.slice(2, -2), ctx, key)}</strong>);
    } else if (token.startsWith('~~') && token.endsWith('~~')) {
      nodes.push(<del key={key}>{renderInline(token.slice(2, -2), ctx, key)}</del>);
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(<em key={key}>{renderInline(token.slice(1, -1), ctx, key)}</em>);
    } else if (token.startsWith('[')) {
      const mid = token.indexOf('](');
      const label = token.slice(1, mid);
      const href = token.slice(mid + 2, -1).trim();
      if (SAFE_LINK_SCHEME_RE.test(href)) {
        nodes.push(
          <a
            key={key}
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(event) => {
              event.preventDefault();
              void openExternalUrl(href);
            }}
          >
            {renderInline(label, ctx, key)}
          </a>,
        );
      } else {
        nodes.push(label);
      }
    }

    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }
  return nodes;
}

function renderLinesWithBreaks(lines: string[], ctx: InlineContext, keyPrefix: string): ReactNode {
  return lines.map((line, index) => (
    <Fragment key={`${keyPrefix}-l${index}`}>
      {index > 0 && <br />}
      {renderInline(line, ctx, `${keyPrefix}-l${index}`)}
    </Fragment>
  ));
}

export interface StreamingTailBlockProps {
  content: string;
  className?: string;
  citationNumbers?: readonly number[];
  marks?: readonly number[];
  showEvidence?: boolean;
}

/**
 * Pure-React lightweight renderer for the active trailing Markdown block during
 * streaming. Eliminates ProseMirror `setContent` + `DOMParser` churn on every
 * animation frame while preserving identical `.tiptap-viewer` typography and
 * DOM semantics.
 */
const StreamingTailBlockImpl = ({
  content,
  className = '',
  citationNumbers,
  marks,
  showEvidence = true,
}: StreamingTailBlockProps) => {
  const ctx: InlineContext = {
    citationSet: new Set(citationNumbers ?? []),
    marks: marks ?? [],
    showEvidence,
  };

  // 1. Fenced code block (open or closed plain fence).
  const fence = parseSingleFence(content);
  if (fence) {
    return (
      <div className={`tiptap-viewer ${className}`.trim()}>
        <pre data-streaming={fence.closed ? undefined : 'true'}>
          <code className={fence.language ? `language-${fence.language}` : undefined}>
            {fence.code}
          </code>
        </pre>
      </div>
    );
  }

  const lines = content.split('\n');

  // 2. Horizontal rule.
  if (lines.length === 1 && HR_RE.test(lines[0]!)) {
    return (
      <div className={`tiptap-viewer ${className}`.trim()}>
        <hr />
      </div>
    );
  }

  // 3. Heading (single line).
  if (lines.length === 1) {
    const heading = HEADING_RE.exec(lines[0]!);
    if (heading) {
      const level = heading[1]!.length;
      const body = renderInline(heading[2]!, ctx, 'h');
      return (
        <div className={`tiptap-viewer ${className}`.trim()}>
          {level === 1 && <h1>{body}</h1>}
          {level === 2 && <h2>{body}</h2>}
          {level === 3 && <h3>{body}</h3>}
          {level === 4 && <h4>{body}</h4>}
        </div>
      );
    }
  }

  // 4. Simple blockquote.
  const nonEmptyLines = lines.filter((line) => line.trim().length > 0);
  if (nonEmptyLines.length > 0 && nonEmptyLines.every((line) => BLOCKQUOTE_LINE_RE.test(line))) {
    const quoteLines = lines.map((line) => BLOCKQUOTE_LINE_RE.exec(line)?.[1] ?? '');
    return (
      <div className={`tiptap-viewer ${className}`.trim()}>
        <blockquote>
          <p>{renderLinesWithBreaks(quoteLines, ctx, 'bq')}</p>
        </blockquote>
      </div>
    );
  }

  // 5. Simple flat unordered list.
  if (nonEmptyLines.length > 0 && nonEmptyLines.every((line) => UNORDERED_LIST_ITEM_RE.test(line))) {
    return (
      <div className={`tiptap-viewer ${className}`.trim()}>
        <ul>
          {nonEmptyLines.map((line, index) => {
            const match = UNORDERED_LIST_ITEM_RE.exec(line);
            return (
              <li key={index}>
                <p>{renderInline(match?.[1] ?? line, ctx, `ul-${index}`)}</p>
              </li>
            );
          })}
        </ul>
      </div>
    );
  }

  // 6. Simple flat ordered list.
  if (nonEmptyLines.length > 0 && nonEmptyLines.every((line) => ORDERED_LIST_ITEM_RE.test(line))) {
    const firstStart = Number(ORDERED_LIST_ITEM_RE.exec(nonEmptyLines[0]!)?.[1] ?? '1');
    return (
      <div className={`tiptap-viewer ${className}`.trim()}>
        <ol start={firstStart !== 1 ? firstStart : undefined}>
          {nonEmptyLines.map((line, index) => {
            const match = ORDERED_LIST_ITEM_RE.exec(line);
            return (
              <li key={index}>
                <p>{renderInline(match?.[1] ?? line, ctx, `ol-${index}`)}</p>
              </li>
            );
          })}
        </ol>
      </div>
    );
  }

  // 7. Paragraph (handles multi-line streaming prose smoothly).
  return (
    <div className={`tiptap-viewer ${className}`.trim()}>
      <p>{renderLinesWithBreaks(lines, ctx, 'p')}</p>
    </div>
  );
};

export const StreamingTailBlock = memo(StreamingTailBlockImpl);
