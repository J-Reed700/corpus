import { memo } from 'react';

import type * as Wire from '@/lib/bindings';

import { FileColumn } from './FileColumn';
import { directoryOf } from '../model/columns';

import type { ColumnChoices } from './columnTypes';
import type { DiffViewMemory } from './diffViewBuilder';
import type { ColumnViewMode, LineSelection } from '../stores/reviewViewStore';

export interface ColumnStripSlotProps {
  index: number;
  file: Wire.FileChangeDto;
  left: number;
  slotWidth: number;
  columnWidth: number;
  divider: boolean;
  collapsed: boolean;
  focused: boolean;
  viewMode?: ColumnViewMode;
  selection: LineSelection | null;
  memory: DiffViewMemory | null;
  choices: ColumnChoices | undefined;
  discussions: readonly Wire.DiscussionDto[] | undefined;
}

/**
 * Memoized virtualized slot in `ColumnStrip`. Keeps only per-column props so
 * sibling `FileColumn`s skip re-rendering when an unrelated column changes
 * focus, selection, or width; strip-wide configuration and callbacks arrive
 * via `ReviewColumnContext`.
 */
function ColumnStripSlotView({
  index,
  file,
  left,
  slotWidth,
  columnWidth,
  divider,
  collapsed,
  focused,
  viewMode,
  selection,
  memory,
  choices,
  discussions,
}: ColumnStripSlotProps) {
  const path = file.path;

  return (
    <div className="review-slot" data-flip={path} style={{ left, width: slotWidth }}>
      {divider && (
        <div className="review-divider" aria-hidden="true" title={directoryOf(path) || 'Top level'}>
          <span className="review-divider__name">{directoryOf(path) || '/'}</span>
        </div>
      )}
      <FileColumn
        index={index}
        file={file}
        width={columnWidth}
        collapsed={collapsed}
        focused={focused}
        viewMode={viewMode}
        selection={selection}
        memory={memory}
        choices={choices}
        discussions={discussions}
      />
    </div>
  );
}

export const ColumnStripSlot = memo(ColumnStripSlotView);
