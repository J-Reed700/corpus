import { useMemo } from 'react';

import { Pin, X } from 'lucide-react';

import { useExplorerStore } from '@/features/explorer/stores/explorerStore';
import { useDirtyPaths } from '@/features/file-edit';
import { cn } from '@/lib/dom/utils';

import { baseName } from '../model/describeLines';

export interface ExplorerTabBarProps {
  root: string;
}

/**
 * Slim 32px scrollable open-file tab bar for Explorer:
 * - Pinned tabs sit leftmost with a pin badge
 * - Preview tabs render in italics until promoted (double-click or edit)
 * - Unsaved files display a crisp accent dirty dot
 * - Middle-click closes any unpinned tab
 */
export function ExplorerTabBar({ root }: ExplorerTabBarProps) {
  const openTabs = useExplorerStore((state) => state.openTabs);
  const openPath = useExplorerStore((state) => state.openPath);
  const openFile = useExplorerStore((state) => state.openFile);
  const pinTab = useExplorerStore((state) => state.pinTab);
  const togglePinTab = useExplorerStore((state) => state.togglePinTab);
  const closeTab = useExplorerStore((state) => state.closeTab);
  const dirtyList = useDirtyPaths(root);
  const dirtySet = useMemo<ReadonlySet<string>>(() => new Set(dirtyList), [dirtyList]);

  if (openTabs.length === 0) return null;

  return (
    <div
      role="tablist"
      aria-label="Open files"
      className="flex h-8 shrink-0 items-stretch overflow-x-auto border-b border-border-subtle bg-surface-sunken/60 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
    >
      {openTabs.map((tab) => {
        const active = tab.path === openPath;
        const dirty = dirtySet.has(tab.path);
        const name = baseName(tab.path);

        return (
          <div
            key={tab.path}
            role="tab"
            aria-selected={active}
            tabIndex={active ? 0 : -1}
            title={tab.path}
            onClick={() => openFile(tab.path)}
            onDoubleClick={() => pinTab(tab.path)}
            onAuxClick={(event) => {
              if (event.button === 1) {
                event.preventDefault();
                closeTab(tab.path);
              }
            }}
            onMouseDown={(event) => {
              // Prevent browser autoscroll circle on middle-click.
              if (event.button === 1) event.preventDefault();
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                openFile(tab.path);
              }
            }}
            className={cn(
              'group relative flex h-full max-w-[180px] shrink-0 cursor-default select-none items-center gap-1.5 border-r border-border-subtle px-2.5 text-xs transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-ring',
              active
                ? 'bg-bg text-text-primary'
                : 'bg-transparent text-text-secondary hover:bg-[hsl(var(--text-primary)/0.04)] hover:text-text-primary',
            )}
          >
            {active && <span aria-hidden="true" className="absolute inset-x-0 top-0 h-[1.5px] bg-accent" />}
            {dirty && (
              <span
                aria-label="Unsaved changes"
                title="Unsaved changes"
                className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent"
              />
            )}
            <span
              className={cn(
                'min-w-0 truncate font-mono text-[11.5px]',
                tab.preview && !tab.pinned && 'italic',
                active && 'font-medium',
              )}
            >
              {name}
            </span>
            <button
              type="button"
              aria-label={tab.pinned ? `Unpin ${name}` : `Pin ${name}`}
              title={tab.pinned ? 'Unpin tab' : 'Pin tab'}
              onClick={(event) => {
                event.stopPropagation();
                togglePinTab(tab.path);
              }}
              className={cn(
                'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-xs text-text-muted transition-opacity hover:bg-[hsl(var(--text-primary)/0.08)] hover:text-text-primary focus-visible:opacity-100 focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring',
                tab.pinned ? 'text-accent opacity-100' : 'opacity-0 group-hover:opacity-100',
              )}
            >
              <Pin className="h-2.5 w-2.5" strokeWidth={2} aria-hidden="true" />
            </button>
            {!tab.pinned && (
              <button
                type="button"
                aria-label={`Close ${name}`}
                title="Close tab"
                onClick={(event) => {
                  event.stopPropagation();
                  closeTab(tab.path);
                }}
                className={cn(
                  'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-xs text-text-muted transition-opacity hover:bg-[hsl(var(--text-primary)/0.08)] hover:text-text-primary focus-visible:opacity-100 focus-visible:outline-hidden focus-visible:ring-1 focus-visible:ring-ring',
                  active ? 'opacity-80 hover:opacity-100' : 'opacity-0 group-hover:opacity-100',
                )}
              >
                <X className="h-3 w-3" strokeWidth={2} aria-hidden="true" />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
