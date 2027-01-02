import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { Check, GitBranch, MessageSquare } from 'lucide-react';

import { useDirtyPaths } from '@/features/file-edit';
import type * as Wire from '@/lib/bindings';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

import { Minimap } from './Minimap';
import { StatusBadge } from './StatusBadge';
import { useSetViewed } from '../api/queries';
import { useCachedDiffSummaries, type MinimapSummary } from '../hooks/useCachedDiffSummaries';
import { useTangentCounts } from '../hooks/useTangentCounts';
import { directoryOf, dividersBefore, orderColumns } from '../model/columns';
import { describeFile, splitPath } from '../model/fileLabels';
import { lineStats, plural } from '../model/format';
import { isLaidOut, nextTileVertically, type TileRect } from '../model/mapNavigation';
import { biggestChange } from '../model/minimap';
import { useReviewViewStore } from '../stores/reviewViewStore';

import type { RoundRevisions } from '../model/tangents';

export interface MapGridProps {
  reviewId: string;
  snapshotId: string;
  /** Already filtered by the backend, in tree order. */
  files: readonly Wire.FileChangeDto[];
  focusedPath: string | null;
  /** The repository's folder and the round's commits: which tangents each file has. */
  root: string | null;
  round: RoundRevisions;
  /** A tile was chosen: zoom into its file. */
  onOpen: (path: string) => void;
}

const MOVES: Readonly<Record<string, number>> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1 };
const MIN_TILE_WIDTH = 236;
const GRID_GAP = 10;
const GRID_HORIZONTAL_PADDING = 40;
const HEADING_ROW_HEIGHT = 30;
const TILE_ROW_HEIGHT = 136;
const INITIAL_MAP_RECT = { width: 960, height: 720 };
const OBSERVE_MAP_RECT = createObserveElementRect(INITIAL_MAP_RECT);
const VIRTUAL_OVERSCAN = 8;

type MapVirtualRow =
  | { kind: 'heading'; key: string; directory: string }
  | { kind: 'tiles'; key: string; files: readonly Wire.FileChangeDto[] };

function computeColumnCount(containerWidth: number): number {
  const inner = Math.max(0, containerWidth - GRID_HORIZONTAL_PADDING);
  if (inner <= 0) return 1;
  return Math.max(1, Math.floor((inner + GRID_GAP) / (MIN_TILE_WIDTH + GRID_GAP)));
}

interface FileTileProps {
  file: Wire.FileChangeDto;
  reviewId: string;
  snapshotId: string;
  summary: MinimapSummary | null;
  /** How many tangents of the round the file has. */
  tangents: number;
  biggest: number;
  /** The file has text that is typed in and not saved (design §12.13). */
  unsaved: boolean;
  /** The file the reader is in. */
  lit: boolean;
  /** The one tile in the tab order. */
  tabbable: boolean;
  onOpen: () => void;
  onFocus: () => void;
  onToggleViewed: () => void;
  registerTile: (path: string, li: HTMLLIElement | null, button: HTMLButtonElement | null) => void;
}

/** One file of the map: what its column's header says, and a thumbnail of where it changed. */
function FileTile({
  file,
  reviewId,
  snapshotId,
  summary,
  tangents,
  biggest,
  unsaved,
  lit,
  tabbable,
  onOpen,
  onFocus,
  onToggleViewed,
  registerTile,
}: FileTileProps) {
  const liRef = useRef<HTMLLIElement | null>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);

  useLayoutEffect(() => {
    registerTile(file.path, liRef.current, buttonRef.current);
    return () => registerTile(file.path, null, null);
  }, [file.path, registerTile]);

  const { directory, name } = splitPath(file.path);
  const discussions = file.openDiscussions;
  return (
    <li
      ref={liRef}
      data-path={file.path}
      data-flip={file.path}
      data-viewed={file.viewed === 'yes' || undefined}
      data-lit={lit || undefined}
      className="review-tile"
    >
      <button
        ref={buttonRef}
        type="button"
        tabIndex={tabbable ? 0 : -1}
        aria-current={lit ? 'true' : undefined}
        aria-label={`${describeFile(file, tangents, unsaved)}. Zoom in`}
        title={file.path}
        className="review-tile__open"
        onClick={onOpen}
        onFocus={onFocus}
      >
        <span className="review-tile__title">
          <StatusBadge status={file.status} />
          <span className="review-tile__name">{name}</span>
        </span>
        <span className="review-tile__directory">{directory || ' '}</span>
        <Minimap
          file={file}
          reviewId={reviewId}
          snapshotId={snapshotId}
          summary={summary}
          biggest={biggest}
          className="review-tile__minimap"
        />
        <span className="review-tile__facts">
          <span className="tabular-nums">
            {file.added !== null && file.removed !== null ? lineStats(file.added, file.removed) : 'Not counted yet'}
          </span>
          {discussions > 0 && (
            <span aria-hidden="true" title={plural(discussions, 'open discussion', 'open discussions')} className="review-tile__count">
              <MessageSquare className="h-3 w-3" />
              {discussions}
            </span>
          )}
          {tangents > 0 && (
            <span aria-hidden="true" title={plural(tangents, 'tangent', 'tangents')} className="review-tile__count text-accent">
              <GitBranch className="h-3 w-3" />
              {tangents}
            </span>
          )}
          {unsaved && <span aria-hidden="true" title="Unsaved changes" className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />}
        </span>
      </button>
      <button
        type="button"
        tabIndex={-1}
        aria-pressed={file.viewed === 'yes'}
        aria-label={`Viewed: ${file.path}`}
        title="Viewed (v)"
        className="review-tile__viewed"
        onClick={onToggleViewed}
      >
        <Check aria-hidden="true" className="h-3.5 w-3.5" strokeWidth={2.25} />
      </button>
    </li>
  );
}

/**
 * Virtualized map of the change (design §12.12): responsive rows of file tiles
 * with O(1) ref lookup, O(1) unsaved Set lookup, and one shared QueryCache
 * summary subscription for all minimaps.
 */
export function MapGrid({ reviewId, snapshotId, files, focusedPath, root, round, onOpen }: MapGridProps) {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const tileNodes = useRef<Map<string, { li: HTMLLIElement; button: HTMLButtonElement }>>(new Map());
  const [columnCount, setColumnCount] = useState(3);

  const columnOrder = useReviewViewStore((state) => state.columnOrder);
  const setFocusedPath = useReviewViewStore((state) => state.setFocusedPath);
  const setViewed = useSetViewed();

  const tiles = useMemo(() => orderColumns(files, columnOrder), [columnOrder, files]);
  const biggest = useMemo(() => biggestChange(files), [files]);
  const tangentsOf = useTangentCounts(root, round);
  const unsavedList = useDirtyPaths(root);
  const unsavedSet = useMemo<ReadonlySet<string>>(() => new Set(unsavedList), [unsavedList]);
  // One shared cache subscription for every tile's minimap — zero per-row useQuery observers.
  const summaries = useCachedDiffSummaries(reviewId, snapshotId);

  useLayoutEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const updateColumns = () => {
      const width = el.getBoundingClientRect().width;
      if (width > 0) setColumnCount(computeColumnCount(width));
    };
    updateColumns();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(updateColumns);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const { rows, tilePositions, tileIndexByPath } = useMemo(() => {
    const paths = tiles.map((file) => file.path);
    const starts = dividersBefore(paths);
    const builtRows: MapVirtualRow[] = [];
    const positions = new Map<string, { rowIndex: number; colIndex: number }>();
    const indexByPath = new Map<string, number>();

    let bucket: Wire.FileChangeDto[] = [];
    const flushBucket = () => {
      for (let i = 0; i < bucket.length; i += columnCount) {
        const slice = bucket.slice(i, i + columnCount);
        const rowIndex = builtRows.length;
        slice.forEach((item, colIndex) => {
          positions.set(item.path, { rowIndex, colIndex });
        });
        builtRows.push({
          kind: 'tiles',
          key: `row:${slice[0]?.path ?? rowIndex}`,
          files: slice,
        });
      }
      bucket = [];
    };

    tiles.forEach((file, index) => {
      indexByPath.set(file.path, index);
      const needsHeading = columnOrder === 'tree' && (index === 0 || starts[index] === true);
      if (needsHeading) {
        flushBucket();
        const dir = directoryOf(file.path) || 'Top level';
        builtRows.push({ kind: 'heading', key: `heading:${dir}:${index}`, directory: dir });
      }
      bucket.push(file);
    });
    flushBucket();

    return { rows: builtRows, tilePositions: positions, tileIndexByPath: indexByPath };
  }, [columnCount, columnOrder, tiles]);

  const tabbable = useMemo(
    () => (focusedPath !== null && tileIndexByPath.has(focusedPath) ? focusedPath : (tiles[0]?.path ?? null)),
    [focusedPath, tileIndexByPath, tiles],
  );

  const getItemKey = useCallback((index: number) => rows[index]?.key ?? index, [rows]);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollerRef.current,
    getItemKey,
    estimateSize: (index) => (rows[index]?.kind === 'heading' ? HEADING_ROW_HEIGHT : TILE_ROW_HEIGHT),
    observeElementRect: OBSERVE_MAP_RECT,
    initialRect: INITIAL_MAP_RECT,
    overscan: VIRTUAL_OVERSCAN,
    useAnimationFrameWithResizeObserver: true,
  });

  const registerTile = useCallback((path: string, li: HTMLLIElement | null, button: HTMLButtonElement | null) => {
    if (li && button) tileNodes.current.set(path, { li, button });
    else tileNodes.current.delete(path);
  }, []);

  const focusTile = useCallback(
    (path: string, preventScroll = false) => {
      const pos = tilePositions.get(path);
      if (pos !== undefined) virtualizer.scrollToIndex(pos.rowIndex, { align: 'auto' });
      const node = tileNodes.current.get(path);
      if (node) {
        node.button.focus({ preventScroll });
        return;
      }
      if (typeof requestAnimationFrame === 'function') {
        requestAnimationFrame(() => tileNodes.current.get(path)?.button.focus({ preventScroll }));
      }
    },
    [tilePositions, virtualizer],
  );

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    const current = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-path]') : null;
    const currentPath = current?.dataset.path;
    const at = currentPath !== undefined ? tileIndexByPath.get(currentPath) : undefined;
    const file = at !== undefined ? tiles[at] : undefined;
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || !file || at === undefined) return;
    if (event.key === 'v') {
      event.preventDefault();
      setViewed.mutate({ reviewId, snapshotId, path: file.path, viewed: file.viewed !== 'yes' });
      return;
    }
    const step = MOVES[event.key];
    if (step === undefined) return;
    event.preventDefault();

    const vertical = event.key === 'ArrowUp' || event.key === 'ArrowDown';
    let next: Wire.FileChangeDto | undefined;

    if (vertical) {
      // Collect currently mounted tile rects from our O(1) ref map (zero querySelectorAll scans).
      const rects: TileRect[] = [];
      for (const [path, { li }] of tileNodes.current) {
        const { top, left } = li.getBoundingClientRect();
        rects.push({ path, top, left });
      }
      if (isLaidOut(rects)) {
        const seen = nextTileVertically(rects, file.path, step < 0 ? -1 : 1);
        const seenIdx = seen ? tileIndexByPath.get(seen) : undefined;
        next = seenIdx !== undefined ? tiles[seenIdx] : undefined;
      } else {
        const pos = tilePositions.get(file.path);
        const hasRealLayout = (scrollerRef.current?.getBoundingClientRect().width ?? 0) > 0;
        if (pos && hasRealLayout) {
          let rowCursor = pos.rowIndex + (step < 0 ? -1 : 1);
          while (rowCursor >= 0 && rowCursor < rows.length && rows[rowCursor]?.kind !== 'tiles') {
            rowCursor += step < 0 ? -1 : 1;
          }
          const targetRow = rows[rowCursor];
          if (targetRow?.kind === 'tiles') {
            next = targetRow.files[Math.min(pos.colIndex, targetRow.files.length - 1)];
          }
        } else {
          // No layout (jsdom fallback): step one tile at a time.
          next = tiles[Math.min(Math.max(at + step, 0), tiles.length - 1)];
        }
      }
    } else {
      next = tiles[Math.min(Math.max(at + step, 0), tiles.length - 1)];
    }

    if (!next) return;
    setFocusedPath(next.path);
    focusTile(next.path);
  };

  // Arriving from the strip, the tile of the file the reader was in is on screen and holds focus.
  const arrive = useEffectEvent(() => {
    if (!tabbable) return;
    const pos = tilePositions.get(tabbable);
    if (pos !== undefined) virtualizer.scrollToIndex(pos.rowIndex, { align: 'center' });
    const own = tileNodes.current.get(tabbable)?.button;
    if (!own) return;
    own.scrollIntoView?.({ block: 'center' });
    if (document.activeElement === document.body) own.focus({ preventScroll: true });
  });

  useLayoutEffect(() => {
    arrive();
  }, []);

  useEffect(() => {
    if (!focusedPath) return;
    const pos = tilePositions.get(focusedPath);
    if (pos !== undefined) virtualizer.scrollToIndex(pos.rowIndex, { align: 'auto' });
    tileNodes.current.get(focusedPath)?.button.scrollIntoView?.({ block: 'nearest' });
  }, [focusedPath, tilePositions, virtualizer]);

  const virtualItems = virtualizer.getVirtualItems();

  return (
    <div
      ref={scrollerRef}
      role="region"
      aria-label="Map of the changed files"
      className="review-map"
      onKeyDown={move}
    >
      <div
        className="relative w-full"
        style={{ height: `${virtualizer.getTotalSize()}px` }}
      >
        {virtualItems.map((virtualRow) => {
          const row = rows[virtualRow.index];
          if (!row) return null;

          if (row.kind === 'heading') {
            return (
              <div
                key={row.key}
                role="presentation"
                className="review-map__heading"
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: '100%',
                  height: `${virtualRow.size}px`,
                  transform: `translateY(${virtualRow.start}px)`,
                }}
              >
                {row.directory}
              </div>
            );
          }

          return (
            <ul
              key={row.key}
              className="review-map__row"
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                height: `${virtualRow.size}px`,
                transform: `translateY(${virtualRow.start}px)`,
                gridTemplateColumns: `repeat(${columnCount}, minmax(0, 1fr))`,
              }}
            >
              {row.files.map((file) => (
                <FileTile
                  key={file.path}
                  file={file}
                  reviewId={reviewId}
                  snapshotId={snapshotId}
                  summary={summaries.get(file.path) ?? null}
                  tangents={tangentsOf(file)}
                  biggest={biggest}
                  unsaved={unsavedSet.has(file.path)}
                  lit={file.path === focusedPath}
                  tabbable={file.path === tabbable}
                  onOpen={() => onOpen(file.path)}
                  onFocus={() => setFocusedPath(file.path)}
                  onToggleViewed={() =>
                    setViewed.mutate({ reviewId, snapshotId, path: file.path, viewed: file.viewed !== 'yes' })
                  }
                  registerTile={registerTile}
                />
              ))}
            </ul>
          );
        })}
      </div>
    </div>
  );
}
