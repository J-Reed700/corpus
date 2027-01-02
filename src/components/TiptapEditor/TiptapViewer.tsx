import { useCallback, useMemo, useRef, useState, type ClipboardEvent, type KeyboardEvent } from 'react';

import { MediaLightbox } from '@/components/MediaLightbox/MediaLightbox';
import { hasUnclosedFence } from '@/utils/chat/assistantMarkdown';
import {
  FILE_MARK,
  MARK,
  markIndex,
  QUOTE_END,
  QUOTE_START,
  writeMarksAsNumbers,
  type FileTarget,
} from '@/utils/chat/replyPieces';
import { openExternalUrl } from '@/utils/ui/openExternalUrl';

import { figureCredit, type ChatFigure } from './extensions/chatImage';
import { selectedTextWithFormulas } from './extensions/math';
import { splitStreamingMarkdown } from './streamingMarkdownSplit';
import {
  countCitationsInBlocks,
  matchClaimsAcrossChunks,
  parseMarkdownBlocks,
  type BlockClaimSpan,
  type MdBlockNode,
} from './viewer/markdownParser';
import { MarkdownChunkView } from './viewer/markdownRenderer';

import type { ClaimMark } from './extensions/claimMarks';

import './tiptap.css';

export interface TiptapViewerProps {
  content: string;
  className?: string;
  onWikilinkClick?: (title: string) => void;
  /** Source numbers the answer has. A source reference to one of them renders as a citation chip. */
  citationNumbers?: readonly number[];
  /** The source number of each reference mark in `content` (see `drawReply`), by the index the mark carries. */
  marks?: readonly number[];
  /** Checked sentences of this answer. When given, each is drawn with its verdict. */
  claims?: readonly ClaimMark[];
  /** The host acts on a clicked claim, so each is drawn as a button (default false). */
  claimsActivatable?: boolean;
  /** Presentation-only clean reading mode. The markdown and evidence remain intact. */
  showEvidence?: boolean;
  /** Draw links into the folder as file chips (Explorer conversations). */
  codeRefs?: boolean;
  /** The file of each file mark in `content` (see `drawReply`), by the index the mark carries. */
  files?: readonly FileTarget[];
  /** The text is still arriving. A fence it has not closed yet is not drawn as a diagram. */
  streaming?: boolean;
  /** Draw ```mermaid fences as diagrams (default on). */
  diagrams?: boolean;
  /** Attach `data-source-lines` to rendered markdown blocks (default false). */
  sourceLines?: boolean;
  /**
   * A chat answer's pictures, for its `![caption](img-N)` refs. Given (even
   * empty), no other image address is loaded; absent, images render plainly.
   */
  images?: readonly ChatFigure[];
}

const NO_CLAIMS: readonly ClaimMark[] = [];
const NO_MARKS: readonly number[] = [];
const NO_FILES: readonly FileTarget[] = [];
const NO_CLAIM_SPANS: readonly BlockClaimSpan[] = [];
const EMPTY_OFFSETS: ReadonlyMap<number, number> = new Map();
const FENCE_OPEN_LINE = /^ {0,3}(`{3,}|~{3,})/;
const FENCE_CLOSE_LINE = /^ {0,3}(`{3,}|~{3,})[ \t]*$/;
const REFERENCE_DEF_LINE = /^ {0,3}\[[^\]]+\]:/;
const OPEN_QUOTE_PAIR = new RegExp(`\u201c${QUOTE_START}`, 'g');
const CLOSE_QUOTE_PAIR = new RegExp(`\u201d${QUOTE_END}`, 'g');

function hasReferenceDefinitionOutsideCode(content: string): boolean {
  if (!content.includes(']:')) return false;
  const lines = content.split('\n');
  let fenceChar: '`' | '~' | null = null;
  let fenceLen = 0;
  for (const line of lines) {
    if (fenceChar !== null) {
      const closeMarker = FENCE_CLOSE_LINE.exec(line)?.[1];
      if (closeMarker?.[0] === fenceChar && closeMarker.length >= fenceLen) {
        fenceChar = null;
        fenceLen = 0;
      }
      continue;
    }
    const openMatch = FENCE_OPEN_LINE.exec(line);
    if (openMatch) {
      const marker = openMatch[1]!;
      const char = marker[0] as '`' | '~';
      if (!(char === '`' && line.slice(openMatch.index + openMatch[0].length).includes('`'))) {
        fenceChar = char;
        fenceLen = marker.length;
        continue;
      }
    }
    if (REFERENCE_DEF_LINE.test(line)) return true;
  }
  return false;
}

interface ParsedChunk {
  blocks: MdBlockNode[];
  maxMarkIndex: number;
  maxFileIndex: number;
}

function scanChunkMarkBounds(chunk: string): { maxMarkIndex: number; maxFileIndex: number } {
  let maxMarkIndex = -1;
  if (chunk.includes('\uE000')) {
    for (const match of chunk.matchAll(MARK)) {
      const idx = markIndex(match[1]);
      if (idx > maxMarkIndex) maxMarkIndex = idx;
    }
  }
  let maxFileIndex = -1;
  if (chunk.includes('\uE00C')) {
    for (const match of chunk.matchAll(FILE_MARK)) {
      const idx = markIndex(match[1]);
      if (idx > maxFileIndex) maxFileIndex = idx;
    }
  }
  return { maxMarkIndex, maxFileIndex };
}

function cleanCopiedViewerText(rawText: string, marks: readonly number[]): string {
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

/**
 * Pure-React incremental read-only Markdown renderer.
 *
 * Splits streaming and completed documents into memoized top-level block chunks
 * without mounting ProseMirror instances or tearing down settled DOM nodes when
 * `streaming` transitions from `true` to `false`. Raw HTML is disabled (`html: false`).
 */
export function StreamingMarkdownViewer({
  content,
  className = '',
  onWikilinkClick,
  citationNumbers,
  marks = NO_MARKS,
  claims,
  claimsActivatable = false,
  showEvidence = true,
  codeRefs = false,
  files = NO_FILES,
  streaming = false,
  diagrams = true,
  sourceLines = false,
  images,
}: TiptapViewerProps) {
  const [openFigure, setOpenFigure] = useState<ChatFigure | null>(null);
  const parseCacheRef = useRef<Map<string, ParsedChunk>>(new Map());

  const citationSignature = (citationNumbers ?? NO_MARKS).join(',');
  const citationSet = useMemo<ReadonlySet<number>>(
    () => new Set(citationNumbers ?? NO_MARKS),
    // `citationNumbers` contents are captured by `citationSignature` so fresh array
    // literals from callers never bust settled chunk memoization.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [citationSignature],
  );

  // Split into settled + active tail chunks identically during and after streaming
  // (except when global `sourceLines` or cross-block reference link definitions
  // require whole-document parsing) so settled chunks never unmount on stream end.
  const rawChunks = useMemo<string[]>(() => {
    if (!content) return [];
    if (sourceLines || hasReferenceDefinitionOutsideCode(content)) {
      return [content];
    }
    const { settled, tail } = splitStreamingMarkdown(content);
    return tail ? [...settled, tail] : settled;
  }, [content, sourceLines]);

  // Cache parsed ASTs by exact chunk string, keeping only chunks currently in the
  // document so settled blocks reuse object identity while stale prefixes are freed.
  const parsedChunks = useMemo<ParsedChunk[]>(() => {
    const previous = parseCacheRef.current;
    const nextCache = new Map<string, ParsedChunk>();
    const list: ParsedChunk[] = [];
    for (const chunk of rawChunks) {
      let parsed = nextCache.get(chunk) ?? previous.get(chunk);
      if (!parsed) {
        const bounds = scanChunkMarkBounds(chunk);
        parsed = {
          blocks: parseMarkdownBlocks(chunk),
          maxMarkIndex: bounds.maxMarkIndex,
          maxFileIndex: bounds.maxFileIndex,
        };
      }
      nextCache.set(chunk, parsed);
      list.push(parsed);
    }
    parseCacheRef.current = nextCache;
    return list;
  }, [rawChunks]);

  const citationOffsetsPerChunk = useMemo<ReadonlyMap<number, number>[]>(() => {
    if (marks.length === 0 || citationSet.size === 0) {
      return parsedChunks.map(() => EMPTY_OFFSETS);
    }
    const running = new Map<number, number>();
    return parsedChunks.map((chunk) => {
      const snapshot: ReadonlyMap<number, number> = running.size === 0 ? EMPTY_OFFSETS : new Map(running);
      if (chunk.maxMarkIndex >= 0) {
        const counts = countCitationsInBlocks(chunk.blocks, marks, citationSet);
        for (const [num, delta] of counts) {
          running.set(num, (running.get(num) ?? 0) + delta);
        }
      }
      return snapshot;
    });
  }, [parsedChunks, marks, citationSet]);

  const activeClaims = showEvidence ? (claims ?? NO_CLAIMS) : NO_CLAIMS;
  const claimSpansPerChunk = useMemo<readonly (readonly BlockClaimSpan[])[]>(() => {
    if (activeClaims.length === 0) {
      return parsedChunks.map(() => NO_CLAIM_SPANS);
    }
    return matchClaimsAcrossChunks(
      parsedChunks.map((chunk) => chunk.blocks),
      activeClaims,
    );
  }, [parsedChunks, activeClaims]);

  const suspendLastBlock = streaming && hasUnclosedFence(content);
  const imagesPending = streaming && images !== undefined;

  const handleKeyDown = useCallback((event: KeyboardEvent<HTMLDivElement>) => {
    if (
      event.defaultPrevented
      || event.nativeEvent.isComposing
      || event.altKey
      || event.ctrlKey
      || event.metaKey
      || (event.key !== 'Enter' && event.key !== ' ')
    ) {
      return;
    }
    const target = event.target as Element | null;
    if (!target) return;
    const selector = claimsActivatable
      ? '[data-cite], [data-code-ref], [data-claim]'
      : '[data-cite], [data-code-ref]';
    const interactive = target.closest<HTMLElement>(selector);
    if (!interactive || !event.currentTarget.contains(interactive)) return;
    event.preventDefault();
    if (!event.repeat) interactive.click();
  }, [claimsActivatable]);

  const handleCopy = useCallback((event: ClipboardEvent<HTMLDivElement>) => {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return;
    const range = selection.getRangeAt(0);
    if (!event.currentTarget.contains(range.commonAncestorContainer)) return;
    const withFormulas = selectedTextWithFormulas(range);
    const rawText = withFormulas ?? selection.toString();
    const cleaned = cleanCopiedViewerText(rawText, marks);
    if (cleaned === rawText && withFormulas === null) return;
    event.clipboardData.setData('text/plain', cleaned);
    event.preventDefault();
  }, [marks]);

  const viewerClassName = className ? `tiptap-viewer ${className}` : 'tiptap-viewer';

  return (
    <>
      <div
        className={viewerClassName}
        onKeyDown={handleKeyDown}
        onCopy={handleCopy}
      >
        {parsedChunks.map((chunk, index) => (
          <MarkdownChunkView
            key={index}
            blocks={chunk.blocks}
            onWikilinkClick={onWikilinkClick}
            citationSet={citationSet}
            marks={marks}
            maxMarkIndex={chunk.maxMarkIndex}
            citationOffsets={citationOffsetsPerChunk[index] ?? EMPTY_OFFSETS}
            showEvidence={showEvidence}
            claimsActivatable={claimsActivatable}
            claimSpans={claimSpansPerChunk[index] ?? NO_CLAIM_SPANS}
            codeRefs={codeRefs}
            files={files}
            maxFileIndex={chunk.maxFileIndex}
            streaming={imagesPending}
            diagrams={diagrams}
            sourceLines={sourceLines}
            images={images}
            onOpenFigure={setOpenFigure}
            suspendLastCodeBlock={suspendLastBlock && index === parsedChunks.length - 1}
          />
        ))}
      </div>
      {openFigure && (
        <MediaLightbox
          open
          onOpenChange={(open) => { if (!open) setOpenFigure(null); }}
          title={openFigure.sourceTitle ?? 'Picture'}
          caption={(
            <>
              {openFigure.caption}
              {figureCredit(openFigure) && <span className="media-lightbox-credit">{figureCredit(openFigure)}</span>}
            </>
          )}
          actions={openFigure.sourceUrl && /^https?:\/\//i.test(openFigure.sourceUrl) ? (
            <a
              href={openFigure.sourceUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="media-lightbox-action"
              onClick={(e) => {
                e.preventDefault();
                void openExternalUrl(openFigure.sourceUrl!);
              }}
              onAuxClick={(e) => {
                if (e.button === 1) {
                  e.preventDefault();
                  void openExternalUrl(openFigure.sourceUrl!);
                }
              }}
            >
              Open source page
            </a>
          ) : undefined}
        >
          <img
            className="media-lightbox-image"
            src={openFigure.url}
            alt={openFigure.caption}
            width={openFigure.width}
            height={openFigure.height}
          />
        </MediaLightbox>
      )}
    </>
  );
}

StreamingMarkdownViewer.displayName = 'StreamingMarkdownViewer';

export const TiptapViewer = StreamingMarkdownViewer;
