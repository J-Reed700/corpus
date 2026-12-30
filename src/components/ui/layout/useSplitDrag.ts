import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';

export interface UseSplitDragOptions {
  /** Current pane width in pixels. */
  width: number;
  /** Minimum clamped width. */
  min: number;
  /** Maximum clamped width (automatically guarded to `>= min`). */
  max: number;
  /** `1` when the resized pane is left of the handle, `-1` when right of it. */
  side: 1 | -1;
  /** Called on every pointer move with the clamped width. */
  onMove: (width: number) => void;
  /** Called once on pointer up with the final clamped width (optional). */
  onCommit?: (width: number) => void;
  /** Called on pointer cancel with the width before the drag began (optional). */
  onCancel?: (startWidth: number) => void;
  /** Focus the handle element on pointer down when true. */
  focusOnDown?: boolean;
}

/**
 * Shared pointer-capture drag coordinator for split-pane handles.
 * Guards `hasPointerCapture`, tracks active `pointerId`, clamps with `min <= max`,
 * and suspends document text selection while dragging.
 */
export function useSplitDrag({
  width,
  min,
  max,
  side,
  onMove,
  onCommit,
  onCancel,
  focusOnDown = false,
}: UseSplitDragOptions) {
  const safeMax = Math.max(min, max);
  const clamp = useCallback(
    (value: number) => Math.round(Math.min(safeMax, Math.max(min, value))),
    [min, safeMax],
  );
  const dragRef = useRef<{ pointerId: number; startX: number; startWidth: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  // Text selection follows a fast drag across the panes otherwise.
  useEffect(() => {
    if (!dragging) return;
    const previous = document.body.style.userSelect;
    document.body.style.userSelect = 'none';
    return () => {
      document.body.style.userSelect = previous;
    };
  }, [dragging]);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    if (focusOnDown) event.currentTarget.focus();
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = { pointerId: event.pointerId, startX: event.clientX, startWidth: width };
    setDragging(true);
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (drag?.pointerId !== event.pointerId) return;
    onMove(clamp(drag.startWidth + side * (event.clientX - drag.startX)));
  };

  const releaseCapture = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (drag?.pointerId !== event.pointerId) return;
    const finalWidth = clamp(drag.startWidth + side * (event.clientX - drag.startX));
    dragRef.current = null;
    releaseCapture(event);
    setDragging(false);
    onCommit?.(finalWidth);
  };

  const onPointerCancel = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (drag?.pointerId !== event.pointerId) return;
    const startWidth = drag.startWidth;
    dragRef.current = null;
    releaseCapture(event);
    setDragging(false);
    onCancel?.(startWidth);
  };

  const onLostPointerCapture = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (drag?.pointerId !== event.pointerId) return;
    dragRef.current = null;
    setDragging(false);
  };

  return {
    clamp,
    safeMax,
    dragging,
    pointerProps: {
      onPointerDown,
      onPointerMove,
      onPointerUp,
      onPointerCancel,
      onLostPointerCapture,
    },
  };
}
