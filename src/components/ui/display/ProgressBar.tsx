import { cn } from '@/lib/dom/utils';

export type ProgressBarTone = 'accent' | 'success' | 'warning' | 'danger' | 'neutral';
export type ProgressBarSize = 'xs' | 'sm' | 'md';

export interface ProgressBarProps {
  /** Progress value in `[0, max]`. Omit or pass `null` for an indeterminate bar. */
  value?: number | null;
  /** Maximum value (defaults to 100). */
  max?: number;
  /** Semantic fill tone. Defaults to `'accent'`. */
  tone?: ProgressBarTone;
  /** Track height preset (`xs` = 2px, `sm` = 4px, `md` = 6px). Defaults to `'sm'`. */
  size?: ProgressBarSize;
  /** Accessible name for `role="progressbar"`. */
  ariaLabel?: string;
  /** Human-readable value text announced by assistive technology. */
  ariaValueText?: string;
  className?: string;
  indicatorClassName?: string;
}

const SIZE_CLASS: Record<ProgressBarSize, string> = {
  xs: 'h-0.5',
  sm: 'h-1',
  md: 'h-1.5',
};

const TONE_CLASS: Record<ProgressBarTone, string> = {
  accent: 'bg-accent',
  success: 'bg-success',
  warning: 'bg-warning',
  danger: 'bg-danger',
  neutral: 'bg-text-tertiary',
};

/**
 * GPU-composited linear progress bar.
 *
 * Animates strictly via `transform: scaleX(...)` (`transform-origin: left`) so
 * rapid progress updates stay on the compositor thread at 120Hz with zero layout
 * reflow.
 */
export function ProgressBar({
  value,
  max = 100,
  tone = 'accent',
  size = 'sm',
  ariaLabel,
  ariaValueText,
  className,
  indicatorClassName,
}: ProgressBarProps) {
  const safeMax = Number.isFinite(max) && max > 0 ? max : 100;
  const isDeterminate = typeof value === 'number' && Number.isFinite(value);
  const clampedValue = isDeterminate ? Math.max(0, Math.min(safeMax, value)) : undefined;
  const ratio = clampedValue !== undefined ? clampedValue / safeMax : 0;

  return (
    <div
      role="progressbar"
      aria-label={ariaLabel}
      aria-valuemin={0}
      aria-valuemax={safeMax}
      aria-valuenow={clampedValue}
      aria-valuetext={ariaValueText}
      data-state={isDeterminate ? (ratio >= 1 ? 'complete' : 'loading') : 'indeterminate'}
      className={cn(
        'relative w-full overflow-hidden rounded-full bg-[hsl(var(--text-primary)/0.1)]',
        SIZE_CLASS[size],
        className,
      )}
    >
      <div
        data-slot="progress-indicator"
        className={cn(
          'h-full w-full origin-left rounded-full',
          isDeterminate
            ? 'transition-transform duration-base ease-out motion-reduce:transition-none'
            : 'progress-indeterminate',
          TONE_CLASS[tone],
          indicatorClassName,
        )}
        style={isDeterminate ? { transform: `scaleX(${ratio})` } : undefined}
      />
    </div>
  );
}
