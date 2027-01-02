import { useLayoutEffect, useMemo, useRef } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import type * as Wire from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';

import { gitReviewKeys } from '../api/keys';
import { extractMinimapSummary, type MinimapSummary } from '../hooks/useCachedDiffSummaries';
import { MINIMAP_CELLS, minimapCells, minimapGradient, sizeGradient, type MinimapCell } from '../model/minimap';
import { useReviewViewStore } from '../stores/reviewViewStore';

export interface MinimapProps {
  file: Pick<Wire.FileChangeDto, 'path' | 'status' | 'added' | 'removed'>;
  reviewId: string;
  snapshotId: string;
  /** The most lines any file of the review changed: what the size bar is drawn against. */
  biggest: number;
  /**
   * Pre-extracted diff summary provided by the parent's single shared QueryCache
   * subscription (`useCachedDiffSummaries`), avoiding per-row query observers.
   * When omitted (standalone usage), reads the cache synchronously once with zero observers.
   */
  summary?: MinimapSummary | null;
  /** `to bottom` draws the file's lines down the strip, as a thumbnail of the page. */
  direction?: 'to right' | 'to bottom';
  className?: string;
}

const WHOLE: Record<'added' | 'removed', MinimapCell[]> = {
  added: Array.from({ length: MINIMAP_CELLS }, () => ({ added: 1, removed: 0 })),
  removed: Array.from({ length: MINIMAP_CELLS }, () => ({ added: 0, removed: 1 })),
};

/**
 * A file's change as a thin strip (design §12.12): where along the file its
 * changes fall, as hunks, once its diff has been read; until then, only how
 * big the change is, from the counts the list already has. Creates zero
 * `useQuery` observers per row.
 */
export function Minimap({
  file,
  reviewId,
  snapshotId,
  biggest,
  summary,
  direction = 'to right',
  className,
}: MinimapProps) {
  const client = useQueryClient();
  const options = useReviewViewStore((state) => state.diffOptions);
  const resolvedSummary = useMemo(() => {
    if (summary !== undefined) return summary;
    const cached = client.getQueryData<Wire.FileDiffDto>(
      gitReviewKeys.diff(reviewId, snapshotId, file.path, options, false),
    );
    return extractMinimapSummary(cached);
  }, [client, file.path, options, reviewId, snapshotId, summary]);

  const { added, removed, status } = file;
  const background = useMemo(() => {
    const changes = resolvedSummary?.changes ?? [];
    if (resolvedSummary && changes.length > 0) {
      if (resolvedSummary.headNull) return minimapGradient(WHOLE.removed, direction);
      if (resolvedSummary.baseNull) return minimapGradient(WHOLE.added, direction);
      return minimapGradient(minimapCells(changes, resolvedSummary.headLineCount), direction);
    }
    // An added or deleted file is one block, whatever its size.
    if (status === 'added') return minimapGradient(WHOLE.added, direction);
    if (status === 'deleted') return minimapGradient(WHOLE.removed, direction);
    return sizeGradient(added, removed, biggest, direction);
  }, [added, biggest, direction, removed, resolvedSummary, status]);

  // The gradient goes in as a custom property that the stylesheet paints with, so it is one write and no style the page parses.
  const strip = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    strip.current?.style.setProperty('--review-minimap', background);
  }, [background]);

  return <span ref={strip} aria-hidden="true" className={cn('review-minimap', className)} />;
}
