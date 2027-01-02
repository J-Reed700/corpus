import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { Check, ChevronDown, ChevronRight, FolderTree, GitBranch, List, MessageSquare } from 'lucide-react';

import { useDirtyPaths } from '@/features/file-edit';
import type * as Wire from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

import { Minimap } from './Minimap';
import { NotInRound } from './NotInRound';
import { StatusBadge } from './StatusBadge';
import { useDiscussions } from '../api/discussions';
import { useCachedDiffSummaries, type MinimapSummary } from '../hooks/useCachedDiffSummaries';
import { useTangentCounts } from '../hooks/useTangentCounts';
import { orderColumns } from '../model/columns';
import { groupByPath, isFileGone, visibleDiscussions } from '../model/discussions';
import { describeFile, splitPath } from '../model/fileLabels';
import { buildFileRailTree, type FileRailRow } from '../model/fileTree';
import { plural } from '../model/format';
import { biggestChange } from '../model/minimap';
import { useDiscussionViewStore } from '../stores/discussionViewStore';
import { useReviewViewStore } from '../stores/reviewViewStore';

import type { RoundRevisions } from '../model/tangents';

export type FileRailLayout = 'flat' | 'tree';

export interface FileRailProps {
  reviewId: string;
  /** The round the files are of, for the thumbnails of what each changed and the tangents that belong in it. */
  snapshotId?: string;
  round?: RoundRevisions;
  /** The repository's folder, which the tangents of its files and the files typed in are listed by. */
  root?: string | null;
  /** The files the backend returned, in tree order; the rail lists them in the order the strip shows its columns. */
  files: readonly Wire.FileChangeDto[];
  focusedPath: string | null;
  onSelect: (path: string) => void;
  /** Dragging down the list moves through the files as the pointer passes them, without gliding. */
  onScrub?: (path: string) => void;
}

const RAIL_ROW_HEIGHT = 32;
const RAIL_DIR_HEIGHT = 26;
const INITIAL_RAIL_RECT = { width: 232, height: 640 };
const OBSERVE_RAIL_RECT = createObserveElementRect(INITIAL_RAIL_RECT);
const VIRTUAL_OVERSCAN = 12;

interface RailItemProps {
  file: Wire.FileChangeDto;
  reviewId: string;
  snapshotId: string;
  summary: MinimapSummary | null;
  /** How many tangents of the round the file has. */
  tangents: number;
  biggest: number;
  current: boolean;
  tabbable: boolean;
  /** The file has text that is typed in and not saved (design §12.13). */
  unsaved: boolean;
  depth: number;
  showDirectory: boolean;
  onSelect: () => void;
  registerButton: (path: string, el: HTMLButtonElement | null) => void;
}

/** One file of the list: its marks, micro-stats, thumbnail, and the way to its column. */
function RailItem({
  file,
  reviewId,
  snapshotId,
  summary,
  tangents,
  biggest,
  current,
  tabbable,
  unsaved,
  depth,
  showDirectory,
  onSelect,
  registerButton,
}: RailItemProps) {
  const { directory, name } = splitPath(file.path);
  const showStats = file.added !== null && file.removed !== null && (file.added > 0 || file.removed > 0);
  const paddingLeft = depth > 0 ? 10 + depth * 12 : 10;

  return (
    <div className="review-rail-item h-full">
      <button
        ref={(el) => registerButton(file.path, el)}
        type="button"
        tabIndex={tabbable ? 0 : -1}
        data-rail-path={file.path}
        aria-current={current ? 'true' : undefined}
        aria-label={describeFile(file, tangents, unsaved)}
        title={file.path}
        onClick={onSelect}
        style={{ paddingLeft }}
        className={cn(
          'relative flex h-8 w-full items-center gap-1.5 pr-2.5 pb-1 text-left text-ui text-text-secondary transition-colors duration-fast',
          'hover:bg-[hsl(var(--text-primary)/0.05)] hover:text-text-primary',
          'focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring',
          'aria-[current=true]:bg-accent-muted aria-[current=true]:text-text-primary',
        )}
      >
        <StatusBadge status={file.status} />
        <span className="min-w-0 flex-1 truncate">
          <span className={cn(file.viewed === 'yes' && 'text-text-muted')}>{name}</span>
          {showDirectory && directory !== '' && <span className="ml-1.5 text-xs text-text-muted">{directory}</span>}
        </span>
        {showStats && (
          <span
            aria-hidden="true"
            className="flex shrink-0 items-center gap-1 font-mono text-[11px] tabular-nums"
          >
            {(file.added ?? 0) > 0 && <span className="text-success-fg">+{file.added}</span>}
            {(file.removed ?? 0) > 0 && <span className="text-danger-fg">−{file.removed}</span>}
          </span>
        )}
        {file.openDiscussions > 0 && (
          <span
            aria-hidden="true"
            title={plural(file.openDiscussions, 'open discussion', 'open discussions')}
            className="flex shrink-0 items-center gap-0.5 text-xs tabular-nums text-text-muted"
          >
            <MessageSquare className="h-3 w-3" />
            {file.openDiscussions}
          </span>
        )}
        {tangents > 0 && (
          <span
            aria-hidden="true"
            title={plural(tangents, 'tangent', 'tangents')}
            className="flex shrink-0 items-center gap-0.5 text-xs tabular-nums text-accent"
          >
            <GitBranch className="h-3 w-3" />
            {tangents}
          </span>
        )}
        {unsaved && <span aria-hidden="true" title="Unsaved changes" className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />}
        {file.viewed === 'yes' && <Check className="h-3.5 w-3.5 shrink-0 text-success-fg" strokeWidth={2} aria-hidden="true" />}
        {file.viewed === 'changedSince' && (
          <span aria-hidden="true" title="Changed since you viewed it" className="h-1.5 w-1.5 shrink-0 rounded-full bg-warning-fg" />
        )}
        <Minimap
          file={file}
          reviewId={reviewId}
          snapshotId={snapshotId}
          summary={summary}
          biggest={biggest}
          className="review-rail-item__minimap"
        />
      </button>
    </div>
  );
}

/** The file under a point, for scrubbing: jsdom and other environments without layout have none. */
function pathAt(x: number, y: number): string | null {
  if (typeof document.elementFromPoint !== 'function') return null;
  return document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-rail-path]')?.dataset.railPath ?? null;
}

/**
 * Virtualized file filmstrip (design §12.12) supporting Flat and Collapsible
 * Directory Tree modes, `+N/-M` line-change micro-stats, roving keyboard
 * navigation, O(1) unsaved lookup, one shared QueryCache minimap subscription,
 * and RAF-throttled scrubbing.
 */
export function FileRail({ reviewId, snapshotId = '', round, root = null, files, focusedPath, onSelect, onScrub }: FileRailProps) {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const buttonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const order = useReviewViewStore((state) => state.columnOrder);
  const columns = useMemo(() => orderColumns(files, order), [files, order]);
  const [layout, setLayout] = useState<FileRailLayout>('flat');
  const [collapsedDirs, setCollapsedDirs] = useState<ReadonlySet<string>>(() => new Set());
  const [rovingPath, setRovingPath] = useState<string | null>(null);

  const scrub = useRef<{ last: string; moved: boolean } | null>(null);
  const scrubRaf = useRef<number | null>(null);
  const pendingPoint = useRef<{ x: number; y: number; target: HTMLElement; pointerId: number } | null>(null);
  const suppressClick = useRef(false);

  const discussions = useDiscussions(reviewId);
  const unsavedList = useDirtyPaths(root);
  const unsavedSet = useMemo<ReadonlySet<string>>(() => new Set(unsavedList), [unsavedList]);
  const hideResolved = useDiscussionViewStore((state) => state.hideResolved);
  const biggest = useMemo(() => biggestChange(files), [files]);
  const tangentsOf = useTangentCounts(root, round);
  // One shared cache subscription for every row's minimap — zero per-row useQuery observers.
  const summaries = useCachedDiffSummaries(reviewId, snapshotId);

  const gone = useMemo(() => {
    const byPath = groupByPath(visibleDiscussions((discussions.data ?? []).filter(isFileGone), hideResolved));
    return [...byPath].sort(([a], [b]) => a.localeCompare(b)).flatMap(([, discussionsOfFile]) => discussionsOfFile);
  }, [discussions.data, hideResolved]);

  const rows = useMemo<FileRailRow[]>(() => {
    if (layout === 'tree') return buildFileRailTree(columns, collapsedDirs);
    return columns.map((file) => ({ kind: 'file', key: `file:${file.path}`, file, depth: 0 }));
  }, [collapsedDirs, columns, layout]);

  const fileRowIndices = useMemo(() => {
    const byPath = new Map<string, number>();
    const paths: string[] = [];
    rows.forEach((row, index) => {
      if (row.kind === 'file') {
        byPath.set(row.file.path, index);
        paths.push(row.file.path);
      }
    });
    return { byPath, paths };
  }, [rows]);

  const activeTabPath = useMemo(() => {
    if (rovingPath && fileRowIndices.byPath.has(rovingPath)) return rovingPath;
    if (focusedPath && fileRowIndices.byPath.has(focusedPath)) return focusedPath;
    return fileRowIndices.paths[0] ?? null;
  }, [fileRowIndices, focusedPath, rovingPath]);

  const getItemKey = useCallback((index: number) => rows[index]?.key ?? index, [rows]);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollerRef.current,
    getItemKey,
    estimateSize: (index) => (rows[index]?.kind === 'dir' ? RAIL_DIR_HEIGHT : RAIL_ROW_HEIGHT),
    observeElementRect: OBSERVE_RAIL_RECT,
    initialRect: INITIAL_RAIL_RECT,
    overscan: VIRTUAL_OVERSCAN,
    useAnimationFrameWithResizeObserver: true,
  });

  const registerButton = useCallback((path: string, el: HTMLButtonElement | null) => {
    if (el) buttonRefs.current.set(path, el);
    else buttonRefs.current.delete(path);
  }, []);

  const toggleDir = useCallback((dirPath: string) => {
    setCollapsedDirs((prev) => {
      const next = new Set(prev);
      if (next.has(dirPath)) next.delete(dirPath);
      else next.add(dirPath);
      return next;
    });
  }, []);

  useEffect(() => {
    if (!focusedPath) return;
    const rowIndex = fileRowIndices.byPath.get(focusedPath);
    if (rowIndex !== undefined) {
      virtualizer.scrollToIndex(rowIndex, { align: 'auto' });
    }
    buttonRefs.current.get(focusedPath)?.scrollIntoView?.({ block: 'nearest' });
  }, [fileRowIndices.byPath, focusedPath, virtualizer]);

  useEffect(
    () => () => {
      if (scrubRaf.current !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(scrubRaf.current);
      }
    },
    [],
  );

  if (files.length === 0 && gone.length === 0) return null;

  const sampleScrub = (x: number, y: number, target: HTMLElement, pointerId: number) => {
    const current = scrub.current;
    if (!current || !onScrub) return;
    const over = pathAt(x, y);
    if (over === null || over === current.last) return;
    current.last = over;
    // Once the drag leaves the file it started on, the list keeps the pointer even when it leaves the list.
    if (!current.moved) target.setPointerCapture?.(pointerId);
    current.moved = true;
    onScrub(over);
  };

  const startScrub = (event: PointerEvent<HTMLUListElement>) => {
    if (event.button !== 0 || !onScrub) return;
    const start = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-rail-path]')?.dataset.railPath : undefined;
    scrub.current = start ? { last: start, moved: false } : null;
  };

  const moveScrub = (event: PointerEvent<HTMLUListElement>) => {
    const current = scrub.current;
    if (!current || !onScrub) return;
    if (event.buttons === 0) {
      scrub.current = null;
      return;
    }
    const target = event.currentTarget;
    const { clientX: x, clientY: y, pointerId } = event;
    if (scrubRaf.current === null) {
      // Leading edge samples immediately; trailing moves within the same frame coalesce via RAF.
      sampleScrub(x, y, target, pointerId);
      if (typeof requestAnimationFrame === 'function') {
        scrubRaf.current = requestAnimationFrame(() => {
          scrubRaf.current = null;
          const queued = pendingPoint.current;
          pendingPoint.current = null;
          if (queued) sampleScrub(queued.x, queued.y, queued.target, queued.pointerId);
        });
      }
    } else {
      pendingPoint.current = { x, y, target, pointerId };
    }
  };

  const endScrub = () => {
    if (scrubRaf.current !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(scrubRaf.current);
      scrubRaf.current = null;
    }
    // Flush the trailing pointer position so a fast scrub ending before the next frame never drops its final file.
    const queued = pendingPoint.current;
    pendingPoint.current = null;
    if (queued) sampleScrub(queued.x, queued.y, queued.target, queued.pointerId);
    if (scrub.current?.moved) {
      suppressClick.current = true;
      setTimeout(() => {
        suppressClick.current = false;
      }, 0);
    }
    scrub.current = null;
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const { paths, byPath } = fileRowIndices;
    if (paths.length === 0) return;

    const currentEl = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-rail-path]') : null;
    const currentPath = currentEl?.dataset.railPath ?? activeTabPath;
    const currentIdx = currentPath ? paths.indexOf(currentPath) : -1;

    let nextIdx = -1;
    if (event.key === 'ArrowDown') {
      nextIdx = currentIdx < 0 ? 0 : Math.min(paths.length - 1, currentIdx + 1);
    } else if (event.key === 'ArrowUp') {
      nextIdx = currentIdx < 0 ? 0 : Math.max(0, currentIdx - 1);
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = paths.length - 1;
    } else {
      return;
    }

    const nextPath = paths[nextIdx];
    if (!nextPath) return;
    event.preventDefault();
    setRovingPath(nextPath);
    const rowIndex = byPath.get(nextPath);
    if (rowIndex !== undefined) virtualizer.scrollToIndex(rowIndex, { align: 'auto' });
    const focusTarget = () => buttonRefs.current.get(nextPath)?.focus();
    const existing = buttonRefs.current.get(nextPath);
    if (existing) existing.focus();
    else if (typeof requestAnimationFrame === 'function') requestAnimationFrame(focusTarget);
  };

  const virtualItems = virtualizer.getVirtualItems();

  return (
    <nav
      aria-label="Files in this review"
      className="flex w-[232px] shrink-0 flex-col border-r border-border-subtle bg-surface-sunken/70"
    >
      {files.length > 0 && (
        <div className="flex h-7 shrink-0 items-center justify-between border-b border-border-subtle px-2.5">
          <span className="font-mono text-[11px] tabular-nums text-text-muted">
            {plural(files.length, 'file', 'files')}
          </span>
          <div role="tablist" aria-label="File list layout" className="inline-flex items-center gap-0.5 rounded-sm bg-[hsl(var(--text-primary)/0.05)] p-0.5">
            <button
              type="button"
              role="tab"
              aria-selected={layout === 'flat'}
              aria-label="Flat file list"
              title="Flat list"
              onClick={() => setLayout('flat')}
              className={cn(
                'inline-flex h-5 w-5 items-center justify-center rounded-[3px] text-text-muted transition-colors duration-fast',
                layout === 'flat' ? 'bg-surface text-text-primary shadow-control' : 'hover:text-text-primary',
              )}
            >
              <List className="h-3 w-3" aria-hidden="true" />
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={layout === 'tree'}
              aria-label="Directory tree"
              title="Directory tree"
              onClick={() => setLayout('tree')}
              className={cn(
                'inline-flex h-5 w-5 items-center justify-center rounded-[3px] text-text-muted transition-colors duration-fast',
                layout === 'tree' ? 'bg-surface text-text-primary shadow-control' : 'hover:text-text-primary',
              )}
            >
              <FolderTree className="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
        </div>
      )}
      <div ref={scrollerRef} className="min-h-0 flex-1 overflow-y-auto py-1.5">
        <ul
          className="relative m-0 w-full list-none p-0"
          style={{ height: `${virtualizer.getTotalSize()}px` }}
          onPointerDown={startScrub}
          onPointerMove={moveScrub}
          onPointerUp={endScrub}
          onPointerCancel={endScrub}
          onKeyDown={handleKeyDown}
        >
          {virtualItems.map((virtualRow) => {
            const row = rows[virtualRow.index];
            if (!row) return null;

            if (row.kind === 'dir') {
              return (
                <li
                  key={row.key}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    height: `${virtualRow.size}px`,
                    transform: `translateY(${virtualRow.start}px)`,
                  }}
                >
                  <div
                    role="treeitem"
                    aria-expanded={!row.collapsed}
                    tabIndex={0}
                    onClick={() => toggleDir(row.dirPath)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault();
                        toggleDir(row.dirPath);
                      }
                    }}
                    style={{ paddingLeft: 8 + row.depth * 12 }}
                    className="flex h-full cursor-pointer select-none items-center gap-1 pr-2.5 text-xs text-text-muted transition-colors duration-fast hover:bg-[hsl(var(--text-primary)/0.04)] hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring"
                    title={row.dirPath}
                  >
                    {row.collapsed ? (
                      <ChevronRight className="h-3 w-3 shrink-0" aria-hidden="true" />
                    ) : (
                      <ChevronDown className="h-3 w-3 shrink-0" aria-hidden="true" />
                    )}
                    <span className="min-w-0 flex-1 truncate font-mono text-[11px]">{row.label}</span>
                    <span className="shrink-0 font-mono text-[11px] tabular-nums opacity-70">{row.fileCount}</span>
                  </div>
                </li>
              );
            }

            const { file, depth } = row;
            return (
              <li
                key={row.key}
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: '100%',
                  height: `${virtualRow.size}px`,
                  transform: `translateY(${virtualRow.start}px)`,
                }}
              >
                <RailItem
                  file={file}
                  reviewId={reviewId}
                  snapshotId={snapshotId}
                  summary={summaries.get(file.path) ?? null}
                  tangents={tangentsOf(file)}
                  biggest={biggest}
                  current={file.path === focusedPath}
                  tabbable={file.path === activeTabPath}
                  unsaved={unsavedSet.has(file.path)}
                  depth={depth}
                  showDirectory={layout === 'flat'}
                  onSelect={() => {
                    if (!suppressClick.current) {
                      setRovingPath(file.path);
                      onSelect(file.path);
                    }
                  }}
                  registerButton={registerButton}
                />
              </li>
            );
          })}
        </ul>
      </div>
      <NotInRound reviewId={reviewId} discussions={gone} />
    </nav>
  );
}
