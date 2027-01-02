import { type ReactNode } from 'react';

import { cn } from '@/lib/dom/utils';

export type PageHeaderVariant = 'architectural' | 'editorial';

/**
 * PageHeader
 *
 * The unified page title component shared across workspace (`architectural`)
 * and long-form reading/journal (`editorial`) routes.
 *
 * - `variant`: `'architectural'` (default) renders crisp architectural sans;
 *   `'editorial'` renders Source Serif 4 optical-display typography.
 * - `title` is a noun, one line.
 * - `meta` is a single line of data ("1,247 documents · 2 folders"), never
 *   a sentence explaining the page.
 * - `actions` is an optional right-aligned cluster of small ghost or
 *   secondary buttons.
 */
export interface PageHeaderProps {
  title: string;
  description?: string;
  meta?: ReactNode;
  actions?: ReactNode;
  variant?: PageHeaderVariant;
  className?: string;
}

export function PageHeader({
  title,
  description,
  meta,
  actions,
  variant = 'architectural',
  className,
}: PageHeaderProps) {
  return (
    <header
      data-variant={variant}
      className={cn('mb-[var(--density-section-gap)] flex flex-wrap items-end justify-between gap-4', className)}
    >
      <div className="min-w-0">
        <h1
          className={cn(
            'text-text-primary',
            variant === 'editorial'
              ? 'editorial-display font-serif text-[clamp(1.875rem,3vw,2.5rem)] font-normal leading-[1.12] tracking-[-0.03em]'
              : 'font-sans text-3xl font-semibold leading-[1.15] tracking-[-0.025em]',
          )}
        >
          {title}
        </h1>
        {description ? (
          <p className="mt-2 max-w-[62ch] text-sm leading-relaxed text-text-secondary">{description}</p>
        ) : null}
        {meta ? (
          <p className="mt-1.5 text-ui text-text-muted tabular-nums">{meta}</p>
        ) : null}
      </div>
      {actions ? <div className="flex shrink-0 items-center gap-2">{actions}</div> : null}
    </header>
  );
}

/**
 * SectionHeading — the section title used under a PageHeader. Matches the
 * Home screen. Follow it with a `border-t border-border-subtle` container
 * whose rows carry `border-b border-border-subtle`.
 */
export function SectionHeading({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <h2 className={cn('pb-2.5 text-md font-medium tracking-[-0.005em] text-text-primary', className)}>{children}</h2>
  );
}
