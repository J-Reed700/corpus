import { ArrowUpRight } from 'lucide-react';

import { cn } from '@/lib/dom/utils';

/** Suggested prompts, under a line of their own when there is one. Picking one fills the composer rather than sending. */
export function StarterList({ starters, onPick, note, className }: {
  starters: string[];
  onPick: (_text: string) => void;
  /** A line above the prompts, or alone when there are none. */
  note?: string;
  className?: string;
}) {
  return (
    <>
      {note && <p className={cn('text-sm text-[hsl(var(--text-muted))]', starters.length === 0 && 'text-center')}>{note}</p>}
      {starters.length > 0 && (
        <ul className={cn('grid gap-2', note && 'mt-4', className)}>
          {starters.map((starter) => (
            <li key={starter}>
              <button
                type="button"
                onClick={() => onPick(starter)}
                className="pressable group flex w-full items-center justify-between gap-3 rounded-xl border border-border-subtle bg-surface px-4 py-3 text-left font-serif text-sm leading-snug text-text-secondary shadow-sm transition-[border-color,background-color,color,scale] duration-fast hover:border-border-default hover:bg-surface-raised/55 hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
              >
                <span className="min-w-0 flex-1">{starter}</span>
                <ArrowUpRight
                  className="h-3.5 w-3.5 shrink-0 text-text-muted opacity-55 transition-[transform,color,opacity] duration-fast group-hover:-translate-y-0.5 group-hover:translate-x-0.5 group-hover:text-accent group-hover:opacity-100"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
