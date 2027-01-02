import { useEffect, useMemo, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';

import { ProgressBar } from '@/components/ui/display/ProgressBar';
import type * as Wire from '@/lib/bindings';
import { toast } from '@/stores/toastStore';

import { discussionKeys } from '../api/keys';
import { useCancelAiPass, usePassJobs } from '../api/pass';
import { draftIdsOf } from '../model/discussions';
import { plural } from '../model/format';
import { describePass, livePass } from '../model/pass';
import { useReviewViewStore } from '../stores/reviewViewStore';

/** Extracts a `0..100` completion percent from `"Read 3 of 12 files"` style progress messages. */
function parseProgressPercent(message: string): number | null {
  const match = /(\d+)\s+of\s+(\d+)/i.exec(message);
  if (!match) return null;
  const done = Number.parseInt(match[1] ?? '', 10);
  const total = Number.parseInt(match[2] ?? '', 10);
  if (!Number.isFinite(done) || !Number.isFinite(total) || total <= 0) return null;
  return Math.max(0, Math.min(100, (done / total) * 100));
}

/** Extracts a plausible repo-relative file path mentioned inside a pass status message. */
function extractActivePath(message: string): string | null {
  const match = /(?:^|[\s(`'"])([A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)+\.[A-Za-z0-9]+)(?=$|[\s)`'",:;])/.exec(message);
  return match?.[1] ?? null;
}

/**
 * Crisp progress strip above the composer while a background AI pass is queued
 * or reading: GPU `scaleX` progress bar, clickable active-file link when a path
 * is reported, live running finding count from cached drafts, and Cancel action.
 */
export function ReviewChatPass({ reviewId }: { reviewId: string }) {
  const jobs = usePassJobs();
  const { mutate: cancel, isPending } = useCancelAiPass();
  const setFocusedPath = useReviewViewStore((state) => state.setFocusedPath);
  const queryClient = useQueryClient();
  const job = livePass(jobs.data, reviewId);

  // Read live draft finding count from the shared QueryCache without triggering extra fetches.
  const [findingCount, setFindingCount] = useState(0);
  useEffect(() => {
    if (!job) {
      setFindingCount(0);
      return;
    }
    const readCount = () => {
      const cached = queryClient.getQueryData<Wire.DiscussionDto[]>(discussionKeys.list(reviewId, null));
      setFindingCount(cached ? draftIdsOf(cached).length : 0);
    };
    readCount();
    const unsubscribe = queryClient.getQueryCache().subscribe((event) => {
      if (event.type !== 'updated') return;
      const [, kind, keyReview] = event.query.queryKey;
      if (kind === 'discussions' && keyReview === reviewId) readCount();
    });
    return unsubscribe;
  }, [job, queryClient, reviewId]);

  const progress = useMemo(() => {
    if (!job || job.status === 'pending') return null;
    if (job.progressTotal > 0 && job.progressCurrent > 0) {
      return Math.max(0, Math.min(100, (job.progressCurrent / job.progressTotal) * 100));
    }
    return parseProgressPercent(job.progressMessage);
  }, [job]);

  const activeFile = useMemo(
    () => (job?.status === 'running' ? extractActivePath(job.progressMessage) : null),
    [job],
  );

  if (!job) return null;

  const description = describePass(job);

  return (
    <div
      role="status"
      className="flex flex-col gap-1.5 border-t border-border-subtle bg-surface/60 px-4 py-2 text-xs tabular-nums text-text-muted"
    >
      <div className="flex items-center gap-2">
        <span className="min-w-0 flex-1 truncate text-text-secondary">{description}</span>
        {activeFile && (
          <button
            type="button"
            onClick={() => setFocusedPath(activeFile)}
            title={`Jump to ${activeFile}`}
            className="max-w-[160px] shrink-0 truncate rounded-sm px-1 font-mono text-xxs text-accent underline-offset-2 hover:underline focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring"
          >
            {activeFile}
          </button>
        )}
        {findingCount > 0 && (
          <span className="shrink-0 rounded-sm bg-accent-muted px-1.5 py-0.5 font-mono text-xxs font-medium text-accent">
            {plural(findingCount, 'finding', 'findings')}
          </span>
        )}
        <span aria-hidden="true">·</span>
        <button
          type="button"
          disabled={isPending}
          onClick={() =>
            cancel(job.id, { onError: (error) => toast.error("Couldn't cancel the review", { message: error.message }) })
          }
          className="shrink-0 rounded-sm text-text-secondary underline-offset-4 hover:text-text-primary hover:underline focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring disabled:opacity-50"
        >
          Cancel
        </button>
      </div>
      <ProgressBar
        value={progress}
        size="xs"
        tone="accent"
        ariaLabel="Review with AI progress"
        ariaValueText={description}
      />
    </div>
  );
}
