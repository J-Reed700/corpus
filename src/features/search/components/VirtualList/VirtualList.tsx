import { useEffect, useLayoutEffect, useRef, useState } from 'react';

import { useVirtualizer } from '@tanstack/react-virtual';

import type { SearchResult as SearchResultType } from '@/types';
import { createObserveElementRect } from '@/utils/ui/virtualizerRect';

import { SearchResult } from '../SearchResult';

const ESTIMATED_RESULT_HEIGHT = 112;
const INITIAL_RESULTS_RECT = { width: 640, height: 800 };
const OBSERVE_RESULTS_RECT = createObserveElementRect(INITIAL_RESULTS_RECT);

function findScrollAncestor(element: HTMLElement | null): HTMLElement | null {
  let parent = element?.parentElement ?? null;
  while (parent) {
    const { overflowY } = window.getComputedStyle(parent);
    if (overflowY === 'auto' || overflowY === 'scroll') return parent;
    parent = parent.parentElement;
  }
  return null;
}

interface VirtualizedSearchResultsProps {
  results: SearchResultType[];
  query?: string;
  selectedId?: string | null;
  /** Index of the keyboard-active row to keep scrolled into view. */
  activeIndex?: number;
  /** Monotonically incremented when keyboard navigation moves the active row. */
  scrollSignal?: number;
  showQuickPreviewAction?: boolean;
  onResultSelect?: (result: SearchResultType) => void;
  onResultOpen?: (result: SearchResultType) => void;
}

export function VirtualizedSearchResults({
  results,
  query,
  selectedId,
  activeIndex = -1,
  scrollSignal = 0,
  showQuickPreviewAction = false,
  onResultSelect,
  onResultOpen,
}: VirtualizedSearchResultsProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const scrollElRef = useRef<HTMLElement | null>(null);
  const [scrollMargin, setScrollMargin] = useState(0);

  useLayoutEffect(() => {
    const container = containerRef.current;
    const scrollEl = findScrollAncestor(container);
    scrollElRef.current = scrollEl;
    if (!container || !scrollEl) {
      setScrollMargin(0);
      return;
    }
    const updateMargin = () => {
      const containerRect = container.getBoundingClientRect();
      const scrollRect = scrollEl.getBoundingClientRect();
      const next = Math.max(0, Math.round(containerRect.top - scrollRect.top + scrollEl.scrollTop));
      setScrollMargin((prev) => (prev === next ? prev : next));
    };
    updateMargin();
    if (typeof ResizeObserver !== 'function') return;
    const observer = new ResizeObserver(updateMargin);
    observer.observe(scrollEl);
    if (scrollEl.firstElementChild) observer.observe(scrollEl.firstElementChild);
    return () => observer.disconnect();
  }, [results.length]);

  const virtualizer = useVirtualizer({
    count: results.length,
    getScrollElement: () => scrollElRef.current,
    scrollMargin,
    estimateSize: () => ESTIMATED_RESULT_HEIGHT,
    getItemKey: (index) => results[index]?.id ?? index,
    measureElement: (element) => {
      const measured = element.getBoundingClientRect().height;
      return measured > 0 ? measured : ESTIMATED_RESULT_HEIGHT;
    },
    observeElementRect: OBSERVE_RESULTS_RECT,
    initialRect: INITIAL_RESULTS_RECT,
    overscan: 6,
    useAnimationFrameWithResizeObserver: true,
  });

  // Only a keyboard move scrolls: more results or another filter leave the page where it is.
  const followedSignal = useRef(0);
  useEffect(() => {
    if (scrollSignal === followedSignal.current) return;
    followedSignal.current = scrollSignal;
    if (activeIndex < 0 || activeIndex >= results.length) return;
    virtualizer.scrollToIndex(activeIndex, { align: 'auto' });
    // Focus left on another row would make Enter and Space open that one.
    const container = containerRef.current;
    if (container?.contains(document.activeElement)) {
      container
        .querySelector<HTMLElement>(`[data-index="${activeIndex}"] button`)
        ?.focus({ preventScroll: true });
    }
  }, [activeIndex, scrollSignal, results.length, virtualizer]);

  return (
    <div
      ref={containerRef}
      data-active-index={activeIndex >= 0 ? activeIndex : undefined}
      className="overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm"
    >
      <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const result = results[virtualRow.index]!;
          const isSelected = selectedId === result.id;
          return (
            <div
              key={result.id}
              data-index={virtualRow.index}
              data-active-row={isSelected ? 'true' : undefined}
              ref={virtualizer.measureElement}
              className={virtualRow.index < results.length - 1 ? 'border-b border-border-subtle' : undefined}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                transform: `translateY(${virtualRow.start - scrollMargin}px)`,
              }}
            >
              <SearchResult
                result={result}
                query={query}
                isSelected={isSelected}
                showQuickPreviewAction={showQuickPreviewAction}
                onSelect={onResultSelect}
                onOpen={onResultOpen}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}
