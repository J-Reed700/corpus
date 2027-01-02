import { useCallback, useEffect, useRef, type MouseEvent } from 'react';

import type * as Wire from '@/lib/bindings';

import type { InlineBlock } from './diffViewBuilder';
import type { LineCounts, Side } from '../model/anchors';

export interface HunkOverviewRulerProps {
  diff: Wire.TextDiffDto;
  counts: LineCounts;
  blocks: readonly InlineBlock[];
  /** Called when the user clicks or drags on the ruler to jump to a 1-based line. */
  onJumpToLine: (side: Side, line: number) => void;
}

const RULER_WIDTH_PX = 6;
const MIN_TICK_PX = 2;

function resolveTokenColor(el: HTMLElement, cssVar: string, fallback: string): string {
  const value = getComputedStyle(el).getPropertyValue(cssVar).trim();
  return value ? `hsl(${value})` : fallback;
}

/**
 * 6px Canvas Hunk Overview Ruler rendered beside `DiffView` scrollbars.
 * Plots added (`--success`), removed (`--danger`), and modified (`--accent`)
 * hunks plus discussion/tangent markers with click-to-jump navigation.
 */
export function HunkOverviewRuler({ diff, counts, blocks, onJumpToLine }: HunkOverviewRulerProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const totalLines = Math.max(1, counts.head || counts.base || 1);
  const defaultSide: Side = counts.head > 0 ? 'head' : 'base';

  const draw = useCallback(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const height = canvas.clientHeight;
    if (height <= 0) return;

    const dpr = typeof window !== 'undefined' ? Math.max(1, window.devicePixelRatio || 1) : 1;
    const pixelW = Math.round(RULER_WIDTH_PX * dpr);
    const pixelH = Math.round(height * dpr);
    if (canvas.width !== pixelW || canvas.height !== pixelH) {
      canvas.width = pixelW;
      canvas.height = pixelH;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, RULER_WIDTH_PX, height);

    const addColor = resolveTokenColor(canvas, '--success', '#2f9e66');
    const delColor = resolveTokenColor(canvas, '--danger', '#c93c37');
    const modColor = resolveTokenColor(canvas, '--accent', '#a85134');
    const noteColor = resolveTokenColor(canvas, '--warning', '#c48a16');

    const yOf = (line: number) => ((Math.max(1, line) - 1) / totalLines) * height;

    // 1. Hunk marks (left 4px so discussion ticks can gleam cleanly on the right edge or full width)
    for (const change of diff.changes) {
      const hasAdd = change.new.count > 0;
      const hasDel = change.old.count > 0;
      const anchor = defaultSide === 'head' ? change.new.start : change.old.start;
      const span = defaultSide === 'head' ? Math.max(1, change.new.count) : Math.max(1, change.old.count);
      const top = yOf(anchor);
      const tickH = Math.max(MIN_TICK_PX, (span / totalLines) * height);

      ctx.fillStyle = hasAdd && hasDel ? modColor : hasAdd ? addColor : delColor;
      ctx.fillRect(0, top, RULER_WIDTH_PX, tickH);
    }

    // 2. Discussion & tangent ticks (high-visibility markers)
    ctx.fillStyle = noteColor;
    for (const block of blocks) {
      const top = yOf(block.startLine);
      ctx.fillRect(0, top, RULER_WIDTH_PX, 3);
    }
  }, [blocks, defaultSide, diff.changes, totalLines]);

  useEffect(() => {
    draw();
    const canvas = canvasRef.current;
    if (!canvas || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(draw);
    observer.observe(canvas);
    return () => observer.disconnect();
  }, [draw]);

  const jumpFromEvent = useCallback(
    (event: MouseEvent<HTMLCanvasElement>) => {
      const rect = event.currentTarget.getBoundingClientRect();
      if (rect.height <= 0) return;
      const ratio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
      const targetLine = Math.max(1, Math.min(totalLines, Math.round(ratio * (totalLines - 1)) + 1));
      onJumpToLine(defaultSide, targetLine);
    },
    [defaultSide, onJumpToLine, totalLines],
  );

  if (diff.changes.length === 0 && blocks.length === 0) return null;

  return (
    <canvas
      ref={canvasRef}
      width={RULER_WIDTH_PX}
      aria-label="Diff hunk overview ruler"
      title="Click to jump to a hunk or discussion"
      className="review-hunk-ruler"
      onClick={jumpFromEvent}
    />
  );
}
