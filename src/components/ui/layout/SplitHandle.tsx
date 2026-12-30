import type { KeyboardEvent } from 'react';

import { useSplitDrag } from './useSplitDrag';

import '../controls/interactions.css';

const KEY_STEP = 24;

export interface SplitHandleProps {
  label: string;
  width: number;
  min: number;
  max: number;
  /** `1` when the pane is left of the handle, `-1` when it is right of it. */
  side: 1 | -1;
  onResize: (_width: number) => void;
  onReset: () => void;
}

/** A vertical drag handle that sizes the pane on one side of it. */
export function SplitHandle({ label, width, min, max, side, onResize, onReset }: SplitHandleProps) {
  const { clamp, safeMax, dragging, pointerProps } = useSplitDrag({
    width,
    min,
    max,
    side,
    onMove: onResize,
  });

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    onResize(clamp(width + side * (event.key === 'ArrowRight' ? KEY_STEP : -KEY_STEP)));
  };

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
        data-dragging={dragging || undefined}
        {...pointerProps}
        onDoubleClick={onReset}
        onKeyDown={onKeyDown}
      />
    </div>
  );
}
