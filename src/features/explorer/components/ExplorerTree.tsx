import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import {
  ChevronDown,
  ChevronRight,
  Database,
  File,
  FileCode,
  FileCog,
  FileJson,
  FileSpreadsheet,
  FileTerminal,
  FileText,
  Folder,
  FolderOpen,
  Image,
  Lock,
} from 'lucide-react';

import { useExplorerDirListings } from '@/features/explorer/api/queries';
import { useExplorerStore } from '@/features/explorer/stores/explorerStore';
import { useDirtyPaths } from '@/features/file-edit';
import type { ExplorerEntryDto } from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

import { useExplorerGitStatus, type ExplorerGitBadge } from '../hooks/useExplorerGitStatus';

const INDENT_PX = 12;
const ROW_HEIGHT = 26;
const INITIAL_TREE_RECT = { width: 260, height: 600 };
const OBSERVE_TREE_RECT = createObserveElementRect(INITIAL_TREE_RECT);

const CODE_EXTENSIONS = new Set([
  'rs', 'ts', 'tsx', 'js', 'jsx', 'mjs', 'cjs', 'py', 'go', 'java', 'kt', 'swift',
  'c', 'h', 'cc', 'cpp', 'hpp', 'cs', 'rb', 'php', 'html', 'css', 'scss', 'sass',
  'xml', 'lua', 'dart', 'zig', 'ex', 'exs', 'hs', 'scala', 'vue', 'svelte', 'proto',
]);
const SHELL_EXTENSIONS = new Set(['sh', 'zsh', 'bash', 'fish', 'ps1', 'bat', 'cmd']);
const CONFIG_EXTENSIONS = new Set(['toml', 'yaml', 'yml', 'ini', 'cfg', 'conf', 'env']);
const DATA_EXTENSIONS = new Set(['sql', 'db', 'sqlite', 'sqlite3', 'graphql', 'gql']);
const TABLE_EXTENSIONS = new Set(['csv', 'tsv', 'xlsx', 'xls']);
const TEXT_EXTENSIONS = new Set(['md', 'markdown', 'mdx', 'txt', 'rst', 'adoc']);
const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'ico', 'bmp', 'avif']);
const LOCK_NAMES = new Set(['cargo.lock', 'package-lock.json', 'pnpm-lock.yaml', 'yarn.lock', 'poetry.lock']);

/** Crisp monochrome file-type icon mapping (low-chroma, zero rainbow). */
function FileGlyph({ name }: { name: string }) {
  const lower = name.toLowerCase();
  const extension = lower.includes('.') ? lower.split('.').pop()! : '';
  const Icon = LOCK_NAMES.has(lower) || extension === 'lock'
    ? Lock
    : extension === 'json' || extension === 'jsonc'
      ? FileJson
      : SHELL_EXTENSIONS.has(extension) || lower === 'makefile' || lower === 'dockerfile'
        ? FileTerminal
        : CONFIG_EXTENSIONS.has(extension) || lower.startsWith('.')
          ? FileCog
          : DATA_EXTENSIONS.has(extension)
            ? Database
            : TABLE_EXTENSIONS.has(extension)
              ? FileSpreadsheet
              : CODE_EXTENSIONS.has(extension)
                ? FileCode
                : TEXT_EXTENSIONS.has(extension)
                  ? FileText
                  : IMAGE_EXTENSIONS.has(extension)
                    ? Image
                    : File;
  return <Icon className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.6} aria-hidden="true" />;
}

const GIT_BADGE_TONE: Record<ExplorerGitBadge, string> = {
  M: 'text-warning-fg',
  A: 'text-success-fg',
  D: 'text-danger-fg',
  '?': 'text-text-muted',
};

const SKELETON_ROWS = [
  { depth: 0, width: '58%' },
  { depth: 1, width: '70%' },
  { depth: 1, width: '48%' },
  { depth: 0, width: '64%' },
  { depth: 1, width: '52%' },
  { depth: 2, width: '60%' },
  { depth: 0, width: '44%' },
  { depth: 0, width: '54%' },
] as const;

interface Row {
  entry: ExplorerEntryDto;
  depth: number;
  parent: string | null;
}

interface ExplorerTreeRowProps {
  row: Row;
  index: number;
  start: number;
  isOpen: boolean;
  isSelected: boolean;
  isFocused: boolean;
  isPending: boolean;
  isDirty: boolean;
  gitBadge: ExplorerGitBadge | null;
  hasRollupDot: boolean;
  errorMessage?: string;
  onActivate: (_row: Row, _pin?: boolean) => void;
}

const ExplorerTreeRow = memo(
  ({
    row,
    index,
    start,
    isOpen,
    isSelected,
    isFocused,
    isPending,
    isDirty,
    gitBadge,
    hasRollupDot,
    errorMessage,
    onActivate,
  }: ExplorerTreeRowProps) => {
    const { entry } = row;
    const isDir = entry.kind === 'directory';
    return (
      <div
        id={`explorer-row-${index}`}
        role="treeitem"
        aria-level={row.depth + 1}
        aria-expanded={isDir ? isOpen : undefined}
        aria-selected={isSelected}
        data-path={entry.path}
        onClick={() => onActivate(row, false)}
        onDoubleClick={() => {
          if (!isDir) onActivate(row, true);
        }}
        title={entry.ignored ? `${entry.path} (ignored)` : entry.path}
        className={cn(
          'row-hover absolute left-0 right-0 top-0 mx-1 flex cursor-default items-center gap-1.5 rounded-md pr-1.5 text-ui text-text-primary',
          entry.ignored && 'opacity-50',
          isSelected && 'bg-surface font-medium shadow-xs ring-1 ring-inset ring-border-subtle',
          isFocused && 'ring-1 ring-inset ring-ring',
        )}
        style={{
          height: ROW_HEIGHT,
          paddingLeft: 4 + row.depth * INDENT_PX,
          transform: `translateY(${start}px)`,
        }}
      >
        {/* Quiet 1px indent guides for nested levels */}
        {row.depth > 0 &&
          Array.from({ length: row.depth }, (_, level) => (
            <span
              key={level}
              aria-hidden="true"
              className="pointer-events-none absolute top-0 bottom-0 w-px bg-border-subtle"
              style={{ left: 4 + level * INDENT_PX + 6 }}
            />
          ))}

        {isDir ? (
          <>
            {isOpen ? (
              <ChevronDown className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
            )}
            {isOpen ? (
              <FolderOpen className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.6} aria-hidden="true" />
            ) : (
              <Folder className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.6} aria-hidden="true" />
            )}
          </>
        ) : (
          <>
            <span className="w-3.5 shrink-0" aria-hidden="true" />
            <FileGlyph name={entry.name} />
          </>
        )}
        <span className="min-w-0 flex-1 truncate">{entry.name}</span>
        {isDirty && (
          <span
            aria-label="Unsaved changes"
            title="Unsaved changes"
            className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent"
          />
        )}
        {!isDir && gitBadge && (
          <span
            aria-label={`Git status ${gitBadge}`}
            title={`Git status: ${gitBadge}`}
            className={cn('shrink-0 font-mono text-[10.5px] font-semibold', GIT_BADGE_TONE[gitBadge])}
          >
            {gitBadge}
          </span>
        )}
        {isDir && hasRollupDot && !isDirty && (
          <span
            aria-hidden="true"
            title="Contains modified files"
            className="h-1.5 w-1.5 shrink-0 rounded-full bg-warning-fg/75"
          />
        )}
        {isPending && <span className="shrink-0 text-xxs text-text-muted">…</span>}
        {errorMessage && (
          <span className="shrink-0 text-xxs text-danger-fg" title={errorMessage}>
            unreadable
          </span>
        )}
      </div>
    );
  },
);

export interface ExplorerTreeProps {
  root: string;
}

/**
 * Virtualized workspace tree:
 * - Git status indicators (`M`, `A`, `D`, `?` + parent folder rollup dot)
 * - Unsaved dirty dot (plus parent folder dirty rollup)
 * - Quiet 1px indent guides & monochrome file-type icons
 * - Flat row skeletons while reading the root folder
 */
export function ExplorerTree({ root }: ExplorerTreeProps) {
  const expanded = useExplorerStore((state) => state.expanded);
  const openPath = useExplorerStore((state) => state.openPath);
  const toggleExpanded = useExplorerStore((state) => state.toggleExpanded);
  const setExpanded = useExplorerStore((state) => state.setExpanded);
  const openFile = useExplorerStore((state) => state.openFile);
  const [focusedPath, setFocusedPath] = useState<string | null>(null);
  const [hasFocus, setHasFocus] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  const dirtyList = useDirtyPaths(root);
  const { dirtySet, dirtyDirs } = useMemo(() => {
    const files = new Set(dirtyList);
    const dirs = new Set<string>();
    for (const filePath of dirtyList) {
      const parts = filePath.split('/');
      for (let i = 1; i < parts.length; i += 1) {
        dirs.add(parts.slice(0, i).join('/'));
      }
    }
    return { dirtySet: files, dirtyDirs: dirs };
  }, [dirtyList]);

  const gitStatus = useExplorerGitStatus(root);

  const dirs = useMemo(() => ['', ...[...expanded].sort()], [expanded]);
  const listings = useExplorerDirListings(root, dirs);
  const listingByPath = useMemo(
    () => new Map(dirs.map((path, index) => [path, listings[index]] as const)),
    [dirs, listings],
  );

  const rows = useMemo<Row[]>(() => {
    const result: Row[] = [];
    const walk = (path: string, depth: number, parent: string | null) => {
      for (const entry of listingByPath.get(path)?.data?.entries ?? []) {
        result.push({ entry, depth, parent });
        if (entry.kind === 'directory' && expanded.has(entry.path)) walk(entry.path, depth + 1, entry.path);
      }
    };
    walk('', 0, null);
    return result;
  }, [expanded, listingByPath]);

  const rootListing = listingByPath.get('');
  const targetFocusPath = focusedPath ?? openPath;
  const focusedIndex = useMemo(
    () => (targetFocusPath ? rows.findIndex((row) => row.entry.path === targetFocusPath) : -1),
    [rows, targetFocusPath],
  );

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => listRef.current,
    estimateSize: () => ROW_HEIGHT,
    getItemKey: (index) => rows[index]?.entry.path ?? index,
    observeElementRect: OBSERVE_TREE_RECT,
    initialRect: INITIAL_TREE_RECT,
    overscan: 12,
    useAnimationFrameWithResizeObserver: true,
  });

  const scrolledToPath = useRef<string | null>(null);
  useEffect(() => {
    if (!focusedPath || focusedIndex < 0 || scrolledToPath.current === focusedPath) return;
    scrolledToPath.current = focusedPath;
    virtualizer.scrollToIndex(focusedIndex, { align: 'auto' });
  }, [focusedIndex, focusedPath, virtualizer]);

  const activate = useCallback(
    (row: Row, pin = false) => {
      setFocusedPath(row.entry.path);
      if (row.entry.kind === 'directory') toggleExpanded(row.entry.path);
      else openFile(row.entry.path, { preview: !pin });
    },
    [openFile, toggleExpanded],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (rows.length === 0) return;
    const index = focusedIndex < 0 ? 0 : focusedIndex;
    const row = rows[index]!;
    const focus = (next: number) => setFocusedPath(rows[Math.max(0, Math.min(rows.length - 1, next))]!.entry.path);
    switch (event.key) {
      case 'ArrowDown':
        focus(focusedIndex < 0 ? 0 : index + 1);
        break;
      case 'ArrowUp':
        focus(index - 1);
        break;
      case 'Home':
        focus(0);
        break;
      case 'End':
        focus(rows.length - 1);
        break;
      case 'ArrowRight':
        if (row.entry.kind !== 'directory') return;
        if (!expanded.has(row.entry.path)) setExpanded(row.entry.path, true);
        else focus(index + 1);
        break;
      case 'ArrowLeft':
        if (row.entry.kind === 'directory' && expanded.has(row.entry.path)) setExpanded(row.entry.path, false);
        else if (row.parent !== null) setFocusedPath(row.parent);
        break;
      case 'Enter':
      case ' ':
        activate(row, true);
        break;
      default:
        return;
    }
    setHasFocus(true);
    event.preventDefault();
  };

  if (rootListing?.isPending) {
    return (
      <div role="status" aria-label="Reading folder" className="flex flex-col gap-1 px-2 py-2">
        {SKELETON_ROWS.map((item, index) => (
          <div
            key={index}
            className="flex h-6 items-center gap-2"
            style={{ paddingLeft: 4 + item.depth * INDENT_PX }}
          >
            <span className="h-3 w-3 shrink-0 rounded-xs bg-[hsl(var(--text-primary)/0.07)]" />
            <span
              className="h-3 rounded-xs bg-[hsl(var(--text-primary)/0.07)]"
              style={{ width: item.width }}
            />
          </div>
        ))}
      </div>
    );
  }
  if (rootListing?.isError) {
    return (
      <p role="alert" className="px-4 py-3 text-xs text-danger-fg">
        {rootListing.error.message}
      </p>
    );
  }
  if (rows.length === 0) {
    return <p className="px-4 py-3 text-xs text-text-muted">This folder is empty.</p>;
  }

  const activeId = focusedIndex >= 0 ? `explorer-row-${focusedIndex}` : undefined;

  return (
    <div
      ref={listRef}
      role="tree"
      aria-label="Folder"
      tabIndex={0}
      aria-activedescendant={activeId}
      onKeyDown={onKeyDown}
      onFocus={(event) => setHasFocus(event.currentTarget.matches(':focus-visible'))}
      onBlur={() => setHasFocus(false)}
      className="h-full overflow-y-auto py-1 outline-hidden"
    >
      <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const row = rows[virtualRow.index]!;
          const { entry } = row;
          const isDir = entry.kind === 'directory';
          const isOpen = isDir && expanded.has(entry.path);
          const listing = isOpen ? listingByPath.get(entry.path) : undefined;
          return (
            <ExplorerTreeRow
              key={entry.path}
              row={row}
              index={virtualRow.index}
              start={virtualRow.start}
              isOpen={isOpen}
              isSelected={entry.path === openPath}
              isFocused={hasFocus && virtualRow.index === focusedIndex}
              isPending={Boolean(listing?.isPending)}
              isDirty={isDir ? dirtyDirs.has(entry.path) : dirtySet.has(entry.path)}
              gitBadge={isDir ? null : (gitStatus.byPath.get(entry.path) ?? null)}
              hasRollupDot={isDir && gitStatus.changedDirs.has(entry.path)}
              errorMessage={listing?.isError ? listing.error.message : undefined}
              onActivate={activate}
            />
          );
        })}
      </div>
    </div>
  );
}
