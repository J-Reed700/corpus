import { useEffect, useRef, useState } from 'react';

import NumberFlow from '@number-flow/react';

import { cn } from '@/lib/dom/utils';

interface RollingNumberProps {
  value: string;
  className?: string;
}

const PURE_INTEGER_RE = /^\d{1,3}(?:,\d{3})*$|^\d+$/;

function parseFormattedInteger(value: string): number | null {
  const trimmed = value.trim();
  if (!PURE_INTEGER_RE.test(trimmed)) return null;
  const parsed = Number(trimmed.replace(/,/g, ''));
  return Number.isSafeInteger(parsed) ? parsed : null;
}

function canRenderNumberFlow(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof HTMLElement !== 'undefined' &&
    'attachInternals' in HTMLElement.prototype &&
    typeof customElements !== 'undefined'
  );
}

/**
 * Displays a formatted metric string with smooth rolling-digit physics
 * (`@number-flow/react`) for integer metrics in real browsers, and a subtle
 * vertical tick fallback for formatted units (`28 MB`, `10h ago`) or headless
 * environments without Shadow DOM internals.
 */
export function RollingNumber({ value, className }: RollingNumberProps) {
  const prevRef = useRef(value);
  const [ticking, setTicking] = useState(false);

  useEffect(() => {
    if (prevRef.current === value) return;
    prevRef.current = value;
    setTicking(true);
    const timer = setTimeout(() => setTicking(false), 220);
    return () => clearTimeout(timer);
  }, [value]);

  const numericValue = parseFormattedInteger(value);
  if (numericValue !== null && canRenderNumberFlow()) {
    return (
      <NumberFlow
        value={numericValue}
        className={cn('inline-block tabular-nums', className)}
        aria-label={value}
      />
    );
  }

  return (
    <span
      className={cn(
        'inline-block tabular-nums transition-[transform,opacity] duration-base ease-out motion-reduce:transition-none',
        ticking && '-translate-y-0.5 opacity-80',
        className,
      )}
    >
      {value}
    </span>
  );
}
