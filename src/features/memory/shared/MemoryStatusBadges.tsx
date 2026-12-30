import type { MemoryCatalogItemDto } from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { type MemoryStatusLabel, memoryStatusLabels } from '@/shared/memory/formatters';

const TONE_CLASS: Record<MemoryStatusLabel, string> = {
  Replaced: 'bg-[hsl(var(--text-primary)/0.06)] text-text-tertiary',
  Resolved: 'bg-[hsl(var(--text-primary)/0.06)] text-text-tertiary',
  Forgotten: 'bg-[hsl(var(--text-primary)/0.06)] text-text-tertiary',
  Scheduled: 'bg-[hsl(var(--accent)/0.12)] text-[hsl(var(--accent))]',
  Expired: 'bg-[hsl(var(--warning)/0.16)] text-[hsl(var(--warning-fg))]',
};

export function MemoryStatusBadges({
  item,
}: {
  item: Pick<MemoryCatalogItemDto, 'state' | 'forgotten' | 'validFrom' | 'validUntil' | 'supersededBy'>;
}) {
  return memoryStatusLabels(item).map((label) => (
    <span
      key={label}
      className={cn('rounded px-1.5 py-0.5 text-xxs font-medium', TONE_CLASS[label])}
    >
      {label}
    </span>
  ));
}
