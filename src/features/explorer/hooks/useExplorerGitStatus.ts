import { useEffect, useState } from 'react';

import { useQueryClient, type QueryClient } from '@tanstack/react-query';

export type ExplorerGitBadge = 'M' | 'A' | 'D' | '?';

export interface ExplorerGitStatus {
  /** Relative file path -> single-letter git status badge. */
  byPath: ReadonlyMap<string, ExplorerGitBadge>;
  /** Ancestor directory paths containing at least one changed file (for rollup dot). */
  changedDirs: ReadonlySet<string>;
}

const EMPTY_STATUS: ExplorerGitStatus = {
  byPath: new Map(),
  changedDirs: new Set(),
};

interface CachedReviewLike {
  id?: string;
  root?: string | null;
  state?: string;
  comparison?: { mode?: string };
}

interface CachedFileChangeLike {
  path?: string;
  status?: string;
}

interface CachedFileListLike {
  files?: readonly CachedFileChangeLike[];
}

function mapStatus(status: string | undefined): ExplorerGitBadge | null {
  switch (status) {
    case 'modified':
    case 'renamed':
    case 'copied':
    case 'typechange':
      return 'M';
    case 'added':
      return 'A';
    case 'deleted':
      return 'D';
    case 'untracked':
      return '?';
    default:
      return null;
  }
}

function readGitStatusFromCache(client: QueryClient, root: string): ExplorerGitStatus {
  const normRoot = root.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!normRoot) return EMPTY_STATUS;

  // Match any open uncommitted review already in React Query's cache for this root (zero feature-layer imports).
  const reviewIds = new Set<string>();
  const reviews = client.getQueriesData<CachedReviewLike>({ queryKey: ['git-review', 'review'] });
  for (const [, review] of reviews) {
    if (!review?.id || !review.root) continue;
    const revRoot = review.root.replace(/\\/g, '/').replace(/\/+$/, '');
    if (revRoot === normRoot) reviewIds.add(review.id);
  }
  const reviewLists = client.getQueriesData<readonly CachedReviewLike[]>({ queryKey: ['git-review', 'reviews'] });
  for (const [, list] of reviewLists) {
    for (const review of list ?? []) {
      if (!review?.id || !review.root) continue;
      const revRoot = review.root.replace(/\\/g, '/').replace(/\/+$/, '');
      if (revRoot === normRoot) reviewIds.add(review.id);
    }
  }

  if (reviewIds.size === 0) return EMPTY_STATUS;

  const byPath = new Map<string, ExplorerGitBadge>();
  const changedDirs = new Set<string>();

  for (const reviewId of reviewIds) {
    const fileQueries = client.getQueriesData<CachedFileListLike>({
      queryKey: ['git-review', 'files', reviewId],
    });
    for (const [, list] of fileQueries) {
      for (const file of list?.files ?? []) {
        if (!file.path) continue;
        const badge = mapStatus(file.status);
        if (!badge) continue;
        byPath.set(file.path, badge);
        const segments = file.path.split('/');
        for (let i = 1; i < segments.length; i += 1) {
          changedDirs.add(segments.slice(0, i).join('/'));
        }
      }
    }
  }

  return byPath.size > 0 ? { byPath, changedDirs } : EMPTY_STATUS;
}

/**
 * Reads git status badges (`M`, `A`, `D`, `?`) and parent-folder rollup dots
 * for `root` from the shared React Query cache when git-review data is present.
 * Zero extra RPCs and zero cross-feature imports.
 */
export function useExplorerGitStatus(root: string): ExplorerGitStatus {
  const client = useQueryClient();
  const [status, setStatus] = useState<ExplorerGitStatus>(() => readGitStatusFromCache(client, root));

  useEffect(() => {
    setStatus(readGitStatusFromCache(client, root));
    let scheduled = false;
    const flush = () => {
      scheduled = false;
      setStatus(readGitStatusFromCache(client, root));
    };
    const unsubscribe = client.getQueryCache().subscribe((event) => {
      if (event.type !== 'updated' && event.type !== 'added' && event.type !== 'removed') return;
      const [scope, kind] = event.query.queryKey;
      if (scope !== 'git-review' || (kind !== 'files' && kind !== 'review' && kind !== 'reviews')) return;
      if (!scheduled) {
        scheduled = true;
        queueMicrotask(flush);
      }
    });
    return () => {
      unsubscribe();
      scheduled = false;
    };
  }, [client, root]);

  return status;
}
