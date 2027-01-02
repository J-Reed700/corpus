import { useEffect, useMemo, useRef, useState } from 'react';

import { useQueryClient } from '@tanstack/react-query';
import { Command } from 'cmdk';
import { FileCode, Search } from 'lucide-react';

import { useApi } from '@/contexts/ApiContext';
import { explorerDirKey, explorerKeys } from '@/features/explorer/api/queries';
import { useExplorerStore } from '@/features/explorer/stores/explorerStore';
import type { ExplorerListingDto } from '@/lib/bindings';

import { filterFuzzyPaths, type FuzzyPathMatch } from '../model/fuzzyPath';

export interface QuickOpenModalProps {
  root: string;
  open: boolean;
  onClose: () => void;
}

/** How many directory listings to fetch concurrently while warming unloaded folders. */
const SCAN_CONCURRENCY = 4;

/** Renders a path with matched fuzzy character indices highlighted. */
function HighlightedPath({ match }: { match: FuzzyPathMatch }) {
  const { path, indices } = match;
  const slash = path.lastIndexOf('/');
  const dir = slash >= 0 ? path.slice(0, slash) : '';
  const name = slash >= 0 ? path.slice(slash + 1) : path;
  const hitSet = new Set(indices);

  const renderSpan = (text: string, offset: number) =>
    text.split('').map((ch, idx) =>
      hitSet.has(offset + idx) ? (
        <mark key={idx} className="rounded-[2px] bg-accent-muted px-0 text-accent font-semibold">
          {ch}
        </mark>
      ) : (
        <span key={idx}>{ch}</span>
      ),
    );

  return (
    <span className="flex min-w-0 flex-1 items-baseline gap-2 overflow-hidden">
      <span className="shrink-0 font-mono text-xs text-text-primary">{renderSpan(name, slash + 1)}</span>
      {dir && <span className="min-w-0 truncate font-mono text-xxs text-text-muted">{renderSpan(dir, 0)}</span>}
    </span>
  );
}

/**
 * `cmdk`-backed `⌘P` Quick Open modal for Explorer.
 *
 * Immediately offers every file already discovered in cached directory listings
 * and open/recent history, while non-blockingly walking remaining non-ignored
 * subdirectories in the background (cancellable, zero arbitrary file cap).
 */
export function QuickOpenModal({ root, open, onClose }: QuickOpenModalProps) {
  const api = useApi();
  const queryClient = useQueryClient();
  const openTabs = useExplorerStore((state) => state.openTabs);
  const back = useExplorerStore((state) => state.back);
  const openPath = useExplorerStore((state) => state.openPath);
  const showFile = useExplorerStore((state) => state.showFile);

  const [query, setQuery] = useState('');
  const [discovered, setDiscovered] = useState<string[]>([]);
  const [scanning, setScanning] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  // Reset search text each time the modal opens and hydrate from cached listings + background scan.
  useEffect(() => {
    if (!open) return;
    setQuery('');
    const seenFiles = new Set<string>();
    const pendingDirs: string[] = [];
    const visitedDirs = new Set<string>();

    // 1. Seed immediately from open tabs, history, and all cached directory listings.
    if (openPath) seenFiles.add(openPath);
    for (const tab of openTabs) seenFiles.add(tab.path);
    for (const path of back) seenFiles.add(path);

    const cachedDirs = queryClient.getQueriesData<ExplorerListingDto>({
      queryKey: explorerKeys.dirRoot(root),
    });
    for (const [key, listing] of cachedDirs) {
      const dirPath = typeof key[3] === 'string' ? key[3] : '';
      if (!listing) continue;
      visitedDirs.add(dirPath);
      for (const entry of listing.entries) {
        if (entry.ignored) continue;
        if (entry.kind === 'file') seenFiles.add(entry.path);
        else if (entry.kind === 'directory' && !visitedDirs.has(entry.path)) {
          pendingDirs.push(entry.path);
        }
      }
    }
    if (!visitedDirs.has('')) pendingDirs.unshift('');

    setDiscovered([...seenFiles]);

    // 2. Non-blockingly stream remaining non-ignored directories so Quick Open covers the whole workspace.
    let cancelled = false;
    if (pendingDirs.length === 0) return;

    setScanning(true);
    const worker = async () => {
      while (!cancelled && pendingDirs.length > 0) {
        const nextDir = pendingDirs.shift();
        if (nextDir === undefined || visitedDirs.has(nextDir)) continue;
        visitedDirs.add(nextDir);
        try {
          const result = await api.explorerListDir(root, nextDir);
          if (cancelled || !result.ok) continue;
          queryClient.setQueryData(explorerDirKey(root, nextDir), result.data);
          let added = false;
          for (const entry of result.data.entries) {
            if (entry.ignored) continue;
            if (entry.kind === 'file' && !seenFiles.has(entry.path)) {
              seenFiles.add(entry.path);
              added = true;
            } else if (entry.kind === 'directory' && !visitedDirs.has(entry.path)) {
              pendingDirs.push(entry.path);
            }
          }
          if (added && !cancelled) setDiscovered([...seenFiles]);
        } catch {
          // Skip unreadable subdirectories quietly.
        }
      }
    };

    void Promise.all(Array.from({ length: SCAN_CONCURRENCY }, () => worker())).finally(() => {
      if (!cancelled) setScanning(false);
    });

    return () => {
      cancelled = true;
      setScanning(false);
    };
  }, [api, back, open, openPath, openTabs, queryClient, root]);

  useEffect(() => {
    if (open) inputRef.current?.focus();
  }, [open]);

  const recentOrder = useMemo(() => {
    const map = new Map<string, number>();
    let rank = 0;
    if (openPath) {
      map.set(openPath, rank);
      rank += 1;
    }
    for (const tab of openTabs) {
      if (!map.has(tab.path)) {
        map.set(tab.path, rank);
        rank += 1;
      }
    }
    for (let i = back.length - 1; i >= 0; i -= 1) {
      const path = back[i]!;
      if (!map.has(path)) {
        map.set(path, rank);
        rank += 1;
      }
    }
    return map;
  }, [back, openPath, openTabs]);

  const matches = useMemo(
    () => filterFuzzyPaths(discovered, query, recentOrder),
    [discovered, query, recentOrder],
  );

  if (!open) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Quick open file"
      className="fixed inset-0 z-[var(--z-palette,80)] flex items-start justify-center bg-overlay/50 px-4 pt-[14vh]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          onClose();
        }
      }}
    >
      <Command
        shouldFilter={false}
        loop
        className="flex max-h-[60vh] w-full max-w-xl flex-col overflow-hidden rounded-lg border border-border-default bg-surface-overlay shadow-lg"
      >
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border-subtle px-3">
          <Search className="h-4 w-4 shrink-0 text-text-muted" strokeWidth={1.75} aria-hidden="true" />
          <Command.Input
            ref={inputRef}
            value={query}
            onValueChange={setQuery}
            placeholder="Open file by name or path…"
            aria-label="Quick open file"
            className="h-full w-full bg-transparent text-ui text-text-primary placeholder:text-text-muted focus:outline-hidden"
          />
          <span className="shrink-0 font-mono text-xxs tabular-nums text-text-muted">
            {scanning ? `${discovered.length.toLocaleString()}…` : matches.length.toLocaleString()}
          </span>
        </div>

        <Command.List className="min-h-0 flex-1 overflow-y-auto p-1.5">
          {matches.length === 0 ? (
            <Command.Empty className="px-3 py-6 text-center text-xs text-text-muted">
              {scanning ? 'Scanning folder…' : 'No matching files.'}
            </Command.Empty>
          ) : (
            matches.map((match) => (
              <Command.Item
                key={match.path}
                value={match.path}
                onSelect={() => {
                  showFile(match.path);
                  onClose();
                }}
                className="flex cursor-default items-center gap-2 rounded-md px-2.5 py-1.5 text-ui text-text-secondary aria-selected:bg-accent-muted aria-selected:text-text-primary"
              >
                <FileCode className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.6} aria-hidden="true" />
                <HighlightedPath match={match} />
              </Command.Item>
            ))
          )}
        </Command.List>
      </Command>
    </div>
  );
}
