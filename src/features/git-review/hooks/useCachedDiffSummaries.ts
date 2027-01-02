import { useEffect, useState } from 'react';

import { useQueryClient, type QueryClient } from '@tanstack/react-query';

import type * as Wire from '@/lib/bindings';

import { gitReviewKeys } from '../api/keys';
import { useReviewViewStore } from '../stores/reviewViewStore';

/**
 * Lightweight diff summary extracted from cached `FileDiffDto` entries so
 * `Minimap` can paint hunk positions without mounting a `useQuery` observer
 * per row (which would create thousands of observers on large reviews).
 */
export interface MinimapSummary {
  baseNull: boolean;
  headNull: boolean;
  headLineCount: number;
  changes: readonly Wire.LineChangeDto[];
}

export function extractMinimapSummary(diff: Wire.FileDiffDto | undefined): MinimapSummary | null {
  if (!diff) return null;
  return {
    baseNull: diff.base === null,
    headNull: diff.head === null,
    headLineCount: diff.head?.lineCount ?? 0,
    changes: diff.diff.changes,
  };
}

function sameDiffOptions(a: unknown, b: Wire.DiffOptionsDto): boolean {
  if (!a || typeof a !== 'object') return false;
  const candidate = a as Partial<Wire.DiffOptionsDto>;
  return candidate.whitespace === b.whitespace && candidate.eol === b.eol;
}

function readCachedSummaries(
  client: QueryClient,
  reviewId: string,
  snapshotId: string,
  options: Wire.DiffOptionsDto,
): ReadonlyMap<string, MinimapSummary> {
  const map = new Map<string, MinimapSummary>();
  if (!reviewId || !snapshotId) return map;
  const prefix = gitReviewKeys.diffsOf(reviewId);
  for (const query of client.getQueryCache().findAll({ queryKey: prefix })) {
    const [, , , keySnapshot, keyPath, keyOptions, keyExtended] = query.queryKey;
    if (
      keySnapshot !== snapshotId ||
      typeof keyPath !== 'string' ||
      keyExtended !== false ||
      !sameDiffOptions(keyOptions, options)
    ) {
      continue;
    }
    const summary = extractMinimapSummary(query.state.data as Wire.FileDiffDto | undefined);
    if (summary) map.set(keyPath, summary);
  }
  return map;
}

/**
 * Subscribes ONCE to the shared React Query cache for all cached diffs of a
 * review round, returning a path → `MinimapSummary` map. Replaces per-row
 * `useQuery` observers inside `Minimap` with O(1) cache listeners.
 */
export function useCachedDiffSummaries(
  reviewId: string,
  snapshotId: string,
): ReadonlyMap<string, MinimapSummary> {
  const client = useQueryClient();
  const options = useReviewViewStore((state) => state.diffOptions);
  const [summaries, setSummaries] = useState<ReadonlyMap<string, MinimapSummary>>(() =>
    readCachedSummaries(client, reviewId, snapshotId, options),
  );

  useEffect(() => {
    setSummaries(readCachedSummaries(client, reviewId, snapshotId, options));
    if (!reviewId || !snapshotId) return;

    let scheduled = false;
    const flush = () => {
      scheduled = false;
      setSummaries(readCachedSummaries(client, reviewId, snapshotId, options));
    };

    const unsubscribe = client.getQueryCache().subscribe((event) => {
      if (event.type !== 'updated' && event.type !== 'added' && event.type !== 'removed') return;
      const [, kind, keyReview, keySnapshot, , keyOptions, keyExtended] = event.query.queryKey;
      if (
        kind !== 'diff' ||
        keyReview !== reviewId ||
        keySnapshot !== snapshotId ||
        keyExtended !== false ||
        !sameDiffOptions(keyOptions, options)
      ) {
        return;
      }
      if (!scheduled) {
        scheduled = true;
        queueMicrotask(flush);
      }
    });

    return () => {
      unsubscribe();
      scheduled = false;
    };
  }, [client, options, reviewId, snapshotId]);

  return summaries;
}
