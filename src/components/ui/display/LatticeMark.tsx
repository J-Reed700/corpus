import { cn } from '@/lib/dom/utils';

interface LatticeMarkProps {
  className?: string;
}

/**
 * Precision-drafted geometric brand mark for Sourcework: stacked indexed pages
 * with a prominent citation bar on the front sheet. Renders cleanly at 14–28px.
 */
export function LatticeMark({ className }: LatticeMarkProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className={cn('h-4 w-4 shrink-0', className)}
    >
      {/* Back indexed sheet */}
      <path
        d="M9.5 4.25h8.75a1.5 1.5 0 0 1 1.5 1.5v10.5"
        stroke="currentColor"
        strokeOpacity="0.4"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      {/* Front focal sheet */}
      <rect
        x="4.25"
        y="7.25"
        width="12.5"
        height="13.5"
        rx="2"
        stroke="currentColor"
        strokeWidth="1.5"
      />
      {/* Citation bar */}
      <path
        d="M7.5 11.25v5.5"
        stroke="currentColor"
        strokeWidth="1.9"
        strokeLinecap="round"
      />
      {/* Cited passage lines */}
      <path
        d="M10.5 12h3.5M10.5 15.25h2.5"
        stroke="currentColor"
        strokeOpacity="0.72"
        strokeWidth="1.4"
        strokeLinecap="round"
      />
    </svg>
  );
}

export { LatticeMark as CorpusMark };
