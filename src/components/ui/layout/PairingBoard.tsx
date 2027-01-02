import { useEffect, useId, useLayoutEffect, useRef, useState, type PointerEvent } from 'react';

import { GripVertical, X } from 'lucide-react';

import { Button } from '../primitives/button';
import '../controls/interactions.css';

type Connector = { key: number; path: string; x: number; y: number; endX: number; endY: number };

/** How far a press moves before it is a drag rather than a click. */
const DRAG_THRESHOLD_PX = 4;

/** Select or drag pairs. Connections convey assignments, never correctness. */
export function PairingBoard({ leftItems, rightItems, matches, onChange, disabled = false, labelledBy }: {
  leftItems: string[];
  rightItems: string[];
  matches: (number | null)[];
  onChange: (matches: (number | null)[]) => void;
  disabled?: boolean;
  labelledBy: string;
}) {
  const [active, setActive] = useState(0);
  const [dragged, setDragged] = useState<number | null>(null);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const [hovered, setHovered] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const [connectors, setConnectors] = useState<Connector[]>([]);
  const root = useRef<HTMLDivElement>(null);
  const left = useRef<(HTMLButtonElement | null)[]>([]);
  const right = useRef<(HTMLButtonElement | null)[]>([]);
  const hint = useId();
  // A press that has not moved yet is still a click. Kept after the drop too,
  // so the click the browser sends then does not pair a second time. Read here
  // and not from state: a quick drop can arrive before the drag has rendered.
  const drag = useRef<{ index: number; x: number; y: number; phase: 'pressed' | 'dragging' | 'over' } | null>(null);

  useLayoutEffect(() => {
    const measure = () => {
      const bounds = root.current?.getBoundingClientRect();
      if (!bounds?.width) return;
      const next = matches.flatMap((target, index): Connector[] => {
        if (target === null || target === undefined) return [];
        const start = left.current[index]?.parentElement?.getBoundingClientRect();
        const end = right.current[target]?.getBoundingClientRect();
        if (!start || !end) return [];
        const x = start.right - bounds.left + 3, y = start.top + start.height / 2 - bounds.top;
        const endX = end.left - bounds.left - 3, endY = end.top + end.height / 2 - bounds.top;
        const mid = (x + endX) / 2;
        return [{ key: index, x, y, endX, endY, path: `M ${x} ${y} C ${mid} ${y}, ${mid} ${endY}, ${endX} ${endY}` }];
      });
      setConnectors((previous) => JSON.stringify(previous) === JSON.stringify(next) ? previous : next);
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    if (root.current) observer.observe(root.current);
    [...left.current, ...right.current].forEach((element) => { if (element) observer.observe(element); });
    return () => observer.disconnect();
  }, [leftItems, rightItems, matches]);

  const pair = (index: number, target: number | null) => {
    if (disabled) return;
    const next = leftItems.map((_, i) => matches[i] ?? null);
    next[index] = target;
    onChange(next);
    setAnnouncement(target === null ? `${leftItems[index]} is now unmatched.` : `${leftItems[index]} matched to ${rightItems[target]}.`);
    const nextOpen = leftItems.findIndex((_, i) => i > index && next[i] === null);
    const firstOpen = next.findIndex((value) => value === null);
    setActive(target === null ? index : nextOpen >= 0 ? nextOpen : firstOpen >= 0 ? firstOpen : index);
    setDragged(null);
    setHovered(null);
  };

  // Pointer events rather than the browser's drag and drop, which the desktop
  // window keeps for files on Windows.
  const rowUnder = (event: PointerEvent<HTMLElement>) => {
    const row = left.current.findIndex((element) => {
      const box = element?.parentElement?.getBoundingClientRect();
      return box && event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    });
    return row < 0 ? null : row;
  };
  const endDrag = () => { setDragged(null); setHovered(null); };
  const startDrag = (event: PointerEvent<HTMLElement>, index: number) => {
    drag.current = null;
    if (disabled || event.button !== 0) return;
    // Held from the press: one quick move can already be off the card.
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.current = { index, x: event.clientX, y: event.clientY, phase: 'pressed' };
  };
  const moveDrag = (event: PointerEvent<HTMLElement>) => {
    const held = drag.current;
    if (!held || held.phase === 'over') return;
    const x = event.clientX - held.x, y = event.clientY - held.y;
    if (held.phase === 'pressed') {
      if (Math.hypot(x, y) < DRAG_THRESHOLD_PX) return;
      held.phase = 'dragging';
      setDragged(held.index);
    }
    setOffset({ x, y });
    setHovered(rowUnder(event));
  };
  const dropDrag = (event: PointerEvent<HTMLElement>) => {
    const held = drag.current;
    if (held?.phase !== 'dragging') {
      if (held?.phase === 'pressed') drag.current = null;
      return;
    }
    held.phase = 'over';
    const row = rowUnder(event);
    endDrag();
    if (row !== null) pair(row, held.index);
  };
  const cancelDrag = () => { drag.current = null; endDrag(); };

  useEffect(() => {
    if (dragged === null) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      if (drag.current) drag.current.phase = 'over';
      endDrag();
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [dragged]);

  return <div role="group" aria-labelledby={labelledBy} aria-describedby={hint}>
    <div className="ui-pairing-heading"><p id={hint} className="ui-interaction-hint">Choose an item on the left, then its match on the right. Or drag a right-hand card onto its match.</p><span>{leftItems.filter((_, index) => matches[index] != null).length} / {leftItems.length} paired</span></div>
    <div ref={root} className="ui-pairing-board">
      <svg aria-hidden="true" className="ui-pairing-lines">{connectors.map((line) => <g key={line.key} data-active={active === line.key}><path d={line.path} /><circle cx={line.x} cy={line.y} r="2" /><circle cx={line.endX} cy={line.endY} r="2" /></g>)}</svg>
      <div className="ui-pairing-column">{leftItems.map((value, index) => <div key={`${index}-${value}`} className="ui-pairing-left" data-active={active === index} data-paired={matches[index] != null} data-drop-target={hovered === index}>
        <button ref={(element) => { left.current[index] = element; }} type="button" disabled={disabled} aria-label={value} aria-pressed={active === index} aria-description={matches[index] != null ? `Matched to ${rightItems[matches[index]!]}` : 'Unmatched'} onClick={(event) => { setActive(index); if (event.detail === 0) right.current[0]?.focus(); }} className="ui-pairing-card"><span className="ui-pairing-marker">{index + 1}</span><span>{value}</span></button>
        {matches[index] != null && <Button type="button" variant="ghost" size="icon" aria-label={`Clear match for ${value}`} disabled={disabled} onClick={() => pair(index, null)} className="ui-pairing-clear"><X size={13} /></Button>}
      </div>)}</div>
      <div className="ui-pairing-gutter" aria-hidden="true" />
      <div className="ui-pairing-column">{rightItems.map((value, index) => <button ref={(element) => { right.current[index] = element; }} key={`${index}-${value}`} type="button" disabled={disabled} aria-label={value} aria-description={`Match with ${leftItems[active] ?? 'the selected item'}`} className="ui-pairing-card ui-pairing-right" data-paired={matches.includes(index)} data-dragging={dragged === index} style={dragged === index ? { transform: `translate(${offset.x}px, ${offset.y}px)` } : undefined} onClick={(event) => { if (event.detail !== 0 && drag.current?.phase === 'over') { drag.current = null; return; } if (leftItems[active]) pair(active, index); }} onPointerDown={(event) => startDrag(event, index)} onPointerMove={moveDrag} onPointerUp={dropDrag} onPointerCancel={cancelDrag}><span className="ui-pairing-marker">{String.fromCharCode(65 + index)}</span><span>{value}</span><GripVertical size={13} aria-hidden="true" className="ui-pairing-grip" /></button>)}</div>
    </div>
    <p role="status" aria-live="polite" className="sr-only">{announcement}</p>
  </div>;
}
