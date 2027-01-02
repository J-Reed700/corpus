import { type ReactNode } from 'react';

import { Button } from '@/components/ui/primitives/button';
import { cn } from '@/lib/dom/utils';

/**
 * EmptyState
 *
 * One sentence, one way forward. The glyph sits in a quiet tile, the title is
 * set in the reading face, and the single action (with its shortcut, if it has
 * one) is the only thing on the page that looks pressable.
 */
export interface EmptyStateProps {
  icon?: ReactNode;
  title: string;
  description?: string;
  action?: {
    label: string;
    onClick: () => void;
    shortcut?: string;
    disabled?: boolean;
    /** Says more than the label where the label alone is short. */
    ariaLabel?: string;
  };
  /** The page has no other heading: the title is its `h1`. */
  asPageHeading?: boolean;
  /** Below the action, such as why it failed. */
  children?: ReactNode;
  className?: string;
}

export const EmptyState = ({ icon, title, description, action, asPageHeading = false, children, className }: EmptyStateProps) => {
  const Title = asPageHeading ? 'h1' : 'p';
  return (
    <div className={cn('flex flex-col items-center justify-center px-6 py-16 text-center', className)}>
      {icon ? (
        <div className="mb-4 flex h-11 w-11 items-center justify-center rounded-xl bg-[hsl(var(--text-primary)/0.05)] text-text-tertiary shadow-[inset_0_0_0_1px_hsl(var(--text-primary)/0.05)] [&>svg]:h-5 [&>svg]:w-5">
          {icon}
        </div>
      ) : null}
      <Title className="font-sans text-base font-semibold tracking-[-0.015em] text-text-primary">{title}</Title>
      {description ? <p className="mt-1.5 max-w-sm text-ui leading-relaxed text-text-muted">{description}</p> : null}
      {action ? (
        <Button
          type="button"
          variant="outline"
          onClick={action.onClick}
          disabled={action.disabled}
          aria-label={action.ariaLabel}
          className="mt-5 gap-2"
        >
          {action.label}
          {action.shortcut ? <kbd className="kbd">{action.shortcut}</kbd> : null}
        </Button>
      ) : null}
      {children}
    </div>
  );
};
