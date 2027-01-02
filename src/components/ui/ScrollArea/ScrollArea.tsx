import { forwardRef, type HTMLAttributes } from 'react';

import { cn } from '@/lib/dom/utils';

export interface ScrollAreaProps extends HTMLAttributes<HTMLDivElement> {
  /** Scroll axis restriction. Defaults to `'both'` (`overflow-auto`). */
  orientation?: 'vertical' | 'horizontal' | 'both';
  /** Apply subtle vertical scroll-edge fade mask. */
  fadeEdges?: boolean;
}

const ORIENTATION_CLASS = {
  vertical: 'overflow-y-auto overflow-x-hidden',
  horizontal: 'overflow-x-auto overflow-y-hidden',
  both: 'overflow-auto',
} as const;

export const ScrollArea = forwardRef<HTMLDivElement, ScrollAreaProps>(
  ({ children, className, orientation = 'both', fadeEdges = false, ...props }, ref) => (
    <div
      ref={ref}
      className={cn(
        ORIENTATION_CLASS[orientation],
        'overscroll-contain',
        fadeEdges && 'rail-scroll-mask',
        className,
      )}
      {...props}
    >
      {children}
    </div>
  ),
);

ScrollArea.displayName = 'ScrollArea';
