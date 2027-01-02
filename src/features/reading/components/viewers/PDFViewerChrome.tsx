import type { RefObject } from 'react';

import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  FileText,
  ListTree,
  Maximize2,
  Minimize2,
  Rows3,
  Search,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';

export interface PdfOutlineNode {
  title: string;
  dest?: string | unknown[] | null;
  items?: PdfOutlineNode[];
}

export type FitMode = 'custom' | 'width' | 'page';
export type ScrollMode = 'single' | 'continuous';

const TOOLBAR_BUTTON_CLASS =
  'inline-flex h-7 items-center justify-center gap-1 rounded-md px-1.5 text-xs font-medium text-text-secondary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-40';

interface PDFViewerToolbarProps {
  isOutlineOpen: boolean;
  onToggleOutline: () => void;
  scrollMode: ScrollMode;
  onToggleScrollMode: () => void;
  pageNumber: number;
  numPages: number;
  isResolvingPassage: boolean;
  isEditingPage: boolean;
  pageInput: string;
  onPageInputFocus: () => void;
  onPageInputChange: (_value: string) => void;
  onPageInputCommit: () => void;
  onPageInputCancel: () => void;
  onPrevPage: () => void;
  onNextPage: () => void;
  isSearchOpen: boolean;
  onToggleSearch: () => void;
  fitMode: FitMode;
  onToggleFitWidth: () => void;
  onToggleFitPage: () => void;
  effectiveScale: number;
  onZoomOut: () => void;
  onResetZoom: () => void;
  onZoomIn: () => void;
}

export function PDFViewerToolbar({
  isOutlineOpen,
  onToggleOutline,
  scrollMode,
  onToggleScrollMode,
  pageNumber,
  numPages,
  isResolvingPassage,
  isEditingPage,
  pageInput,
  onPageInputFocus,
  onPageInputChange,
  onPageInputCommit,
  onPageInputCancel,
  onPrevPage,
  onNextPage,
  isSearchOpen,
  onToggleSearch,
  fitMode,
  onToggleFitWidth,
  onToggleFitPage,
  effectiveScale,
  onZoomOut,
  onResetZoom,
  onZoomIn,
}: PDFViewerToolbarProps) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle bg-bg px-3 py-2">
      <div className="flex items-center gap-1">
        <button
          type="button"
          onClick={onToggleOutline}
          aria-label="Toggle outline"
          aria-pressed={isOutlineOpen}
          title="Table of contents"
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0 ${
            isOutlineOpen ? 'bg-accent-muted text-accent' : ''
          }`}
        >
          <ListTree className="h-4 w-4" strokeWidth={1.75} />
        </button>

        <button
          type="button"
          onClick={onToggleScrollMode}
          aria-label={
            scrollMode === 'continuous'
              ? 'Switch to single page view'
              : 'Switch to continuous scroll view'
          }
          aria-pressed={scrollMode === 'continuous'}
          title={
            scrollMode === 'continuous'
              ? 'Continuous scroll (click for single page)'
              : 'Single page (click for continuous scroll)'
          }
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0 ${
            scrollMode === 'continuous' ? 'bg-accent-muted text-accent' : ''
          }`}
        >
          {scrollMode === 'continuous' ? (
            <Rows3 className="h-4 w-4" strokeWidth={1.75} />
          ) : (
            <FileText className="h-4 w-4" strokeWidth={1.75} />
          )}
        </button>

        <span className="mx-1 h-4 w-px bg-border-subtle" aria-hidden="true" />

        <button
          type="button"
          onClick={onPrevPage}
          disabled={pageNumber <= 1}
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0`}
          aria-label="Previous page"
          title="Previous page (← or k)"
        >
          <ChevronLeft className="h-4 w-4" />
        </button>

        {isResolvingPassage ? (
          <span className="min-w-[100px] text-center text-xs font-medium tabular-nums text-text-primary">
            Finding the passage…
          </span>
        ) : (
          <div className="inline-flex items-center gap-1 text-xs font-medium tabular-nums text-text-primary">
            <input
              type="text"
              inputMode="numeric"
              aria-label="Page number"
              value={isEditingPage ? pageInput : String(pageNumber)}
              onFocus={onPageInputFocus}
              onChange={(event) => onPageInputChange(event.target.value.replace(/[^0-9]/g, ''))}
              onBlur={onPageInputCommit}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  onPageInputCommit();
                  (event.currentTarget as HTMLInputElement).blur();
                } else if (event.key === 'Escape') {
                  event.preventDefault();
                  onPageInputCancel();
                  (event.currentTarget as HTMLInputElement).blur();
                }
              }}
              className="h-6 w-11 rounded border border-border-default bg-surface px-1.5 text-center text-xs font-medium tabular-nums text-text-primary outline-hidden focus-visible:border-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
            />
            <span className="text-text-muted">/ {numPages || '…'}</span>
          </div>
        )}

        <button
          type="button"
          onClick={onNextPage}
          disabled={numPages === 0 || pageNumber >= numPages}
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0`}
          aria-label="Next page"
          title="Next page (→ or j)"
        >
          <ChevronRight className="h-4 w-4" />
        </button>
      </div>

      <div className="flex items-center gap-1">
        <button
          type="button"
          onClick={onToggleSearch}
          aria-label="Search in PDF"
          aria-pressed={isSearchOpen}
          title="Search in PDF (⌘F)"
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0 ${
            isSearchOpen ? 'bg-accent-muted text-accent' : ''
          }`}
        >
          <Search className="h-3.5 w-3.5" strokeWidth={1.75} />
        </button>

        <span className="mx-1 h-4 w-px bg-border-subtle" aria-hidden="true" />

        <button
          type="button"
          onClick={onToggleFitWidth}
          aria-label="Fit to width"
          aria-pressed={fitMode === 'width'}
          title="Fit to width"
          className={`${TOOLBAR_BUTTON_CLASS} ${
            fitMode === 'width' ? 'bg-accent-muted text-accent' : ''
          }`}
        >
          <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.75} />
          <span className="hidden sm:inline">Width</span>
        </button>

        <button
          type="button"
          onClick={onToggleFitPage}
          aria-label="Fit to page"
          aria-pressed={fitMode === 'page'}
          title="Fit to page"
          className={`${TOOLBAR_BUTTON_CLASS} ${
            fitMode === 'page' ? 'bg-accent-muted text-accent' : ''
          }`}
        >
          <Minimize2 className="h-3.5 w-3.5" strokeWidth={1.75} />
          <span className="hidden sm:inline">Page</span>
        </button>

        <button
          type="button"
          onClick={onZoomOut}
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0`}
          aria-label="Zoom out"
          title="Zoom out (⌘-)"
        >
          <ZoomOut className="h-4 w-4" />
        </button>
        <button
          type="button"
          onClick={onResetZoom}
          className="min-w-[44px] rounded-md px-1 text-center text-xs font-medium tabular-nums text-text-primary transition-colors hover:bg-surface-raised"
          title="Reset zoom (⌘0)"
        >
          {Math.round(effectiveScale * 100)}%
        </button>
        <button
          type="button"
          onClick={onZoomIn}
          className={`${TOOLBAR_BUTTON_CLASS} w-7 px-0`}
          aria-label="Zoom in"
          title="Zoom in (⌘+)"
        >
          <ZoomIn className="h-4 w-4" />
        </button>
      </div>
    </div>
  );
}

interface PDFSearchBarProps {
  inputRef: RefObject<HTMLInputElement | null>;
  query: string;
  onQueryChange: (_value: string) => void;
  isSearching: boolean;
  matchCount: number;
  activeMatchIndex: number;
  onPrevMatch: () => void;
  onNextMatch: () => void;
  onClose: () => void;
}

export function PDFSearchBar({
  inputRef,
  query,
  onQueryChange,
  isSearching,
  matchCount,
  activeMatchIndex,
  onPrevMatch,
  onNextMatch,
  onClose,
}: PDFSearchBarProps) {
  return (
    <div className="flex items-center gap-2 border-b border-border-subtle bg-surface-sunken/70 px-3 py-1.5">
      <Search className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
      <input
        ref={inputRef}
        type="text"
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault();
            if (event.shiftKey) onPrevMatch();
            else onNextMatch();
          } else if (event.key === 'Escape') {
            event.preventDefault();
            onClose();
          }
        }}
        placeholder="Find in PDF…"
        aria-label="Find in PDF"
        className="h-7 min-w-0 flex-1 rounded-md border border-border-default bg-surface px-2 text-xs text-text-primary outline-hidden placeholder:text-text-muted focus-visible:border-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
      />
      <span className="shrink-0 text-xs tabular-nums text-text-muted">
        {isSearching
          ? 'Searching…'
          : query.trim()
            ? matchCount > 0
              ? `${activeMatchIndex + 1} / ${matchCount}`
              : 'No matches'
            : null}
      </span>
      <button
        type="button"
        disabled={matchCount === 0}
        onClick={onPrevMatch}
        aria-label="Previous match"
        className={`${TOOLBAR_BUTTON_CLASS} h-6 w-6 px-0`}
      >
        <ChevronUp className="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        disabled={matchCount === 0}
        onClick={onNextMatch}
        aria-label="Next match"
        className={`${TOOLBAR_BUTTON_CLASS} h-6 w-6 px-0`}
      >
        <ChevronDown className="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        onClick={onClose}
        aria-label="Close search"
        className={`${TOOLBAR_BUTTON_CLASS} h-6 w-6 px-0`}
      >
        <X className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}

function OutlineTree({
  nodes,
  depth = 0,
  onSelect,
}: {
  nodes: PdfOutlineNode[];
  depth?: number;
  onSelect: (_dest: string | unknown[] | null | undefined) => void;
}) {
  return (
    <ul className="space-y-0.5">
      {nodes.map((node, idx) => (
        <li key={`${depth}-${idx}-${node.title}`}>
          <button
            type="button"
            onClick={() => onSelect(node.dest)}
            style={{ paddingLeft: `${8 + depth * 12}px` }}
            className="flex w-full items-center rounded-md py-1.5 pr-2 text-left text-xs text-text-secondary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            title={node.title}
          >
            <span className="truncate">{node.title || 'Untitled section'}</span>
          </button>
          {node.items?.length ? (
            <OutlineTree nodes={node.items} depth={depth + 1} onSelect={onSelect} />
          ) : null}
        </li>
      ))}
    </ul>
  );
}

export function PDFOutlineDrawer({
  outline,
  onSelectDest,
  onClose,
}: {
  outline: PdfOutlineNode[];
  onSelectDest: (_dest: string | unknown[] | null | undefined) => void;
  onClose: () => void;
}) {
  return (
    <aside
      aria-label="PDF outline"
      className="flex w-60 shrink-0 flex-col border-r border-border-subtle bg-bg"
    >
      <div className="flex items-center justify-between border-b border-border-subtle px-3 py-2">
        <span className="text-xs font-semibold text-text-primary">Outline</span>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close outline"
          className="flex h-6 w-6 items-center justify-center rounded-md text-text-muted hover:bg-surface-raised hover:text-text-primary"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {outline.length === 0 ? (
          <p className="px-2 py-4 text-xs text-text-muted">
            This document has no table of contents.
          </p>
        ) : (
          <OutlineTree nodes={outline} onSelect={onSelectDest} />
        )}
      </div>
    </aside>
  );
}
