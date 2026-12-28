import type { ReactNode, RefObject } from 'react';

import { SectionLoading } from '@/components/LoadingState';
import type * as Wire from '@/lib/bindings';

import { ColumnStrip, type AskChatFocus, type ColumnStripHandle } from './ColumnStrip';
import { FileRail } from './FileRail';
import { OverviewColumn } from './forge/OverviewColumn';
import { MapGrid } from './MapGrid';
import { ReferenceColumn } from './ReferenceColumn';
import { describeNoChanges } from '../model/comparison';

import type { ColumnKeep } from './columnKeep';
import type { ReferenceRequest } from '../model/reference';
import type { ZoomLevel } from '../model/zoom';

/** A sentence in the middle of the page, for a list that shows nothing. */
function Notice({
  children,
  action,
}: {
  children: ReactNode;
  action?: { label: string; onClick: () => void };
}) {
  return (
    <div className="flex h-full items-center justify-center px-6">
      <p className="text-center text-sm text-text-muted">
        {children}
        {action && (
          <>
            {' · '}
            <button
              type="button"
              onClick={action.onClick}
              className="rounded-sm text-text-secondary underline-offset-4 hover:text-text-primary hover:underline focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            >
              {action.label}
            </button>
          </>
        )}
      </p>
    </div>
  );
}

export interface ReviewCanvasBodyProps {
  reviewId: string;
  review: Wire.GitReviewDto;
  root: string | null;
  list: Wire.FileChangeListDto | undefined;
  filesError: { message: string } | null;
  shown: Wire.FileChangeDto[];
  focusedPath: string | null;
  zoom: ZoomLevel;
  wideChat: boolean;
  fileListShown: boolean;
  columnKeep: ColumnKeep;
  changeRequestUrl: string | null;
  reference: ReferenceRequest | null;
  stripRef: RefObject<ColumnStripHandle | null>;
  overviewRef: RefObject<HTMLElement | null>;
  onBodyElement: (el: HTMLDivElement | null) => void;
  onClearFilter: () => void;
  onOpenFromMap: (path: string) => void;
  onSelectRailFile: (path: string) => void;
  onScrubRailFile: (path: string) => void;
  onAskChat: (focus: AskChatFocus) => void;
  onCloseReference: () => void;
}

/** Renders the review file rail, overview column, active strip/map body, and reference column. */
export function ReviewCanvasBody({
  reviewId,
  review,
  root,
  list,
  filesError,
  shown,
  focusedPath,
  zoom,
  wideChat,
  fileListShown,
  columnKeep,
  changeRequestUrl,
  reference,
  stripRef,
  overviewRef,
  onBodyElement,
  onClearFilter,
  onOpenFromMap,
  onSelectRailFile,
  onScrubRailFile,
  onAskChat,
  onCloseReference,
}: ReviewCanvasBodyProps) {
  const clearFilter = { label: 'Clear filter', onClick: onClearFilter };

  let body: ReactNode;
  if (!list && filesError) {
    body = <Notice action={clearFilter}>The filter couldn&apos;t be applied: {filesError.message}</Notice>;
  } else if (!list) {
    body = <SectionLoading message="Reading the changes…" />;
  } else if (list.total === 0) {
    body = <Notice>Nothing to review: {describeNoChanges(review.comparison)}.</Notice>;
  } else if (shown.length === 0) {
    body = (
      <Notice action={clearFilter}>
        All {list.total.toLocaleString()} {list.total === 1 ? 'file is' : 'files are'} hidden by the filter
      </Notice>
    );
  } else if (zoom === 'map') {
    body = (
      <MapGrid
        reviewId={reviewId}
        snapshotId={review.snapshot.id}
        files={shown}
        focusedPath={focusedPath}
        root={root}
        round={review.snapshot}
        onOpen={onOpenFromMap}
      />
    );
  } else {
    body = (
      <ColumnStrip
        ref={stripRef}
        review={review}
        files={shown}
        zoom={zoom}
        keep={columnKeep}
        changeRequestUrl={changeRequestUrl}
        onAskChat={onAskChat}
      />
    );
  }

  return (
    /* Hidden, not unmounted, when chat is expanded so editors, drafts and scroll survive. */
    <div className={wideChat ? 'hidden' : 'flex min-h-0 min-w-0 flex-1'}>
      {/* It has nothing to show, and shows nothing, when the round has no files and no discussion lost its file. */}
      {fileListShown && (
        <FileRail
          reviewId={reviewId}
          snapshotId={review.snapshot.id}
          round={review.snapshot}
          root={root}
          files={shown}
          focusedPath={focusedPath}
          // On the map there is no strip to scroll: a file chosen in the list is zoomed into.
          onSelect={onSelectRailFile}
          onScrub={onScrubRailFile}
        />
      )}
      <OverviewColumn ref={overviewRef} review={review} />
      <div ref={onBodyElement} tabIndex={-1} className="relative min-h-0 min-w-0 flex-1 outline-hidden">
        {body}
      </div>
      {reference && (
        <ReferenceColumn request={reference} reviewId={reviewId} root={root} onClose={onCloseReference} />
      )}
    </div>
  );
}
