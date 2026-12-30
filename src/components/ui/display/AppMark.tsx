import { cn } from '@/lib/dom/utils';

interface AppMarkProps {
  className?: string;
}

/**
 * The app's one-colour mark: five lines of text that read as an S. It takes the
 * surrounding text colour, and its lines land on whole pixels at 16px.
 */
export function AppMark({ className }: AppMarkProps) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={cn('h-4 w-4 shrink-0', className)}>
      <rect x="4" y="1.5" width="16" height="3" rx="1.5" />
      <rect x="4" y="6" width="6.5" height="3" rx="1.5" fillOpacity="0.55" />
      <rect x="4" y="10.5" width="16" height="3" rx="1.5" />
      <rect x="13.5" y="15" width="6.5" height="3" rx="1.5" fillOpacity="0.55" />
      <rect x="4" y="19.5" width="16" height="3" rx="1.5" />
    </svg>
  );
}
