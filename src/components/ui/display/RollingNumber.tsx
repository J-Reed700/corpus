import { useEffect, useRef, useState } from 'react';

import { cn } from '@/lib/dom/utils';

interface RollingNumberProps {
  value: string;
  className?: string;
}

/**
 * Displays a formatted metric string with a subtle vertical tick transition
 * whenever the value changes. Keeps the exact string as plain DOM text so
 * screen readers, copy-paste, and tests observe the formatted value directly.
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
