import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

export interface RailHighlightRect {
  x: number;
  y: number;
  width: number;
  height: number;
  animate: boolean;
}

/**
 * Tracks the active `[aria-current="page"]` navigation button inside `<nav>`
 * so a single pure-DOM/CSS highlight pill slides smoothly between primary,
 * import, and footer items without pulling `framer-motion` into the shell.
 */
export function useRailHighlight(activeView: string, compact: boolean) {
  const navRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);
  const prevViewRef = useRef<string | null>(null);
  const hasMeasuredRef = useRef(false);
  const [pill, setPill] = useState<RailHighlightRect | null>(null);

  const measure = useCallback((shouldAnimate: boolean) => {
    const nav = navRef.current;
    const activeEl = nav?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!nav || !activeEl) {
      hasMeasuredRef.current = false;
      setPill((prev) => (prev === null ? prev : null));
      return;
    }

    const navRect = nav.getBoundingClientRect();
    const itemRect = activeEl.getBoundingClientRect();
    if (itemRect.height <= 0 || itemRect.width <= 0) {
      hasMeasuredRef.current = false;
      setPill((prev) => (prev === null ? prev : null));
      return;
    }

    let top = itemRect.top;
    let bottom = itemRect.bottom;
    const scroll = scrollRef.current;
    if (scroll?.contains(activeEl)) {
      const scrollRect = scroll.getBoundingClientRect();
      if (scrollRect.height > 0) {
        top = Math.max(top, scrollRect.top);
        bottom = Math.min(bottom, scrollRect.bottom);
      }
    }

    const height = bottom - top;
    if (height <= 0) {
      hasMeasuredRef.current = false;
      setPill((prev) => (prev === null ? prev : null));
      return;
    }

    const animate = shouldAnimate && hasMeasuredRef.current;
    hasMeasuredRef.current = true;

    const next: RailHighlightRect = {
      x: itemRect.left - navRect.left,
      y: top - navRect.top,
      width: itemRect.width,
      height,
      animate,
    };

    setPill((prev) => {
      if (prev === null) return next;
      return prev.x === next.x &&
        prev.y === next.y &&
        prev.width === next.width &&
        prev.height === next.height &&
        prev.animate === next.animate
        ? prev
        : next;
    });
  }, []);

  useLayoutEffect(() => {
    const viewChanged = prevViewRef.current !== null && prevViewRef.current !== activeView;
    prevViewRef.current = activeView;
    measure(viewChanged);
  }, [activeView, compact, measure]);

  useEffect(() => {
    const onLayoutChange = () => measure(false);
    const scroll = scrollRef.current;
    scroll?.addEventListener('scroll', onLayoutChange, { passive: true });

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(onLayoutChange);
      if (navRef.current) observer.observe(navRef.current);
      if (scroll) observer.observe(scroll);
      if (footerRef.current) observer.observe(footerRef.current);
    }

    return () => {
      scroll?.removeEventListener('scroll', onLayoutChange);
      observer?.disconnect();
    };
  }, [measure]);

  return { navRef, scrollRef, footerRef, pill };
}
