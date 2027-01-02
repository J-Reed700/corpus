import type { RefObject } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';
import { Command } from 'cmdk';
import { FileText, type LucideIcon } from 'lucide-react';

import { CommandItem } from '../CommandItem';

export interface PaletteCommandEntry {
  id: string;
  group: string;
  label: string;
  value: string;
  icon: LucideIcon;
  shortcut?: string;
  description?: string;
  keywords?: readonly string[];
  onSelect: () => void;
}

export interface PaletteSearchRow {
  kind: 'document';
  key: string;
  value: string;
  name: string;
  path: string;
  score: string;
  onSelect: () => void;
}

export type VirtualPaletteRow =
  | { kind: 'heading'; key: string; heading: string }
  | { kind: 'command'; key: string; entry: PaletteCommandEntry }
  | PaletteSearchRow;

const HEADING_HEIGHT = 28;
const ITEM_HEIGHT = 42;
const ITEM_WITH_DESC_HEIGHT = 54;

interface VirtualizedCommandRowsProps {
  rows: readonly VirtualPaletteRow[];
  scrollElementRef: RefObject<HTMLDivElement | null>;
}

/**
 * Virtualizes long Command Palette lists with `@tanstack/react-virtual` so
 * hundreds of commands, spaces, references, or search hits stay responsive.
 */
export function VirtualizedCommandRows({
  rows,
  scrollElementRef,
}: VirtualizedCommandRowsProps) {
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollElementRef.current,
    getItemKey: (index) => rows[index].key,
    estimateSize: (index) => {
      const row = rows[index];
      if (row.kind === 'heading') return HEADING_HEIGHT;
      if (row.kind === 'document') return row.path ? ITEM_WITH_DESC_HEIGHT : ITEM_HEIGHT;
      return row.entry.description ? ITEM_WITH_DESC_HEIGHT : ITEM_HEIGHT;
    },
    overscan: 8,
    initialRect: { width: 580, height: 360 },
  });

  return (
    <div
      data-testid="palette-virtual-list"
      style={{
        height: `${virtualizer.getTotalSize()}px`,
        position: 'relative',
        width: '100%',
      }}
    >
      {virtualizer.getVirtualItems().map((virtualRow) => {
        const row = rows[virtualRow.index];
        if (!row) return null;
        return (
          <div
            key={virtualRow.key}
            data-index={virtualRow.index}
            ref={virtualizer.measureElement}
            style={{
              position: 'absolute',
              top: 0,
              left: 0,
              width: '100%',
              transform: `translateY(${virtualRow.start}px)`,
            }}
          >
            {row.kind === 'heading' ? (
              <div className="command-virtual-heading" role="presentation">
                {row.heading}
              </div>
            ) : row.kind === 'document' ? (
              <Command.Item
                value={row.value}
                onSelect={row.onSelect}
                className="command-item group rounded-lg outline-hidden transition-colors duration-75"
              >
                <div className="flex items-start gap-3 px-3 py-2">
                  <FileText
                    className="mt-0.5 h-4 w-4 shrink-0 text-text-muted transition-colors duration-75 group-aria-selected:text-accent"
                    strokeWidth={1.75}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-baseline justify-between gap-3">
                      <span className="truncate text-sm text-text-primary group-aria-selected:font-medium">
                        {row.name}
                      </span>
                      <span className="shrink-0 font-mono text-xxs tabular-nums text-text-muted group-aria-selected:text-accent">
                        {row.score}
                      </span>
                    </div>
                    {row.path ? <p className="truncate text-xs text-text-muted">{row.path}</p> : null}
                  </div>
                </div>
              </Command.Item>
            ) : (
              <CommandItem
                icon={row.entry.icon}
                label={row.entry.label}
                shortcut={row.entry.shortcut}
                description={row.entry.description}
                value={row.entry.value}
                onSelect={row.entry.onSelect}
              />
            )}
          </div>
        );
      })}
    </div>
  );
}
