import { cn } from '@/lib/dom/utils';

interface LatticeMarkProps {
  className?: string;
}

/**
 * Precision-drafted geometric brand mark for Lattice: two interlaced isometric
 * planes meeting at three accented lattice nodes. Renders cleanly at 14–28px.
 */
export function LatticeMark({ className }: LatticeMarkProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className={cn('h-4 w-4 shrink-0', className)}
    >
      <path
        d="M12 2.75 20.25 7.5 12 12.25 3.75 7.5 12 2.75Z"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
      <path
        d="M3.75 12 12 16.75 20.25 12"
        stroke="currentColor"
        strokeOpacity="0.62"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M3.75 16.5 12 21.25 20.25 16.5"
        stroke="currentColor"
        strokeOpacity="0.34"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="12" cy="7.5" r="1.45" fill="currentColor" />
    </svg>
  );
}
