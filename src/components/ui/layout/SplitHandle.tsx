import type { KeyboardEvent } from 'react';

import { useSplitDrag } from './useSplitDrag';

import '../controls/interactions.css';

const KEY_STEP = 24;
const KEY_STEP_LARGE = 64;

export interface SplitHandleProps {
  label: string;
  width: number;
  min: number;
  max: number;
  /** `1` when the pane is left of the handle, `-1` when it is right of it. */
  side: 1 | -1;
  onResize: (_width: number) => void;
  /** Called on double-click to restore the pane's default width. */
  onReset?: () => void;
  /** Optional fallback width restored on double-click when `onReset` is omitted. */
  defaultWidth?: number;
}

/** A vertical drag handle that sizes the pane on one side of it. */
export function SplitHandle({
  label,
  width,
  min,
  max,
  side,
  onResize,
  onReset,
  defaultWidth,
}: SplitHandleProps) {
  const { clamp, safeMax, dragging, pointerProps } = useSplitDrag({
    width,
    min,
    max,
    side,
    onMove: onResize,
  });

  const handleReset = () => {
    if (onReset) {
      onReset();
      return;
    }
    if (defaultWidth !== undefined) {
      onResize(clamp(defaultWidth));
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Home') {
      event.preventDefault();
      onResize(clamp(min));
      return;
    }
    if (event.key === 'End') {
      event.preventDefault();
      onResize(clamp(safeMax));
      return;
    }
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const step = event.shiftKey ? KEY_STEP_LARGE : KEY_STEP;
    onResize(clamp(width + side * (event.key === 'ArrowRight' ? step : -step)));
  };

  const canReset = Boolean(onReset) || defaultWidth !== undefined;

  return (
    <div className="ui-split">
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label={label}
        aria-valuenow={clamp(width)}
        aria-valuemin={Math.round(min)}
        aria-valuemax={Math.round(safeMax)}
        tabIndex={0}
        title={canReset ? 'Drag to resize · Double-click to reset' : 'Drag to resize'}
        data-dragging={dragging || undefined}
        {...pointerProps}
        onDoubleClick={canReset ? handleReset : undefined}
        onKeyDown={onKeyDown}
      />
    </div>
  );
}
