import { Button } from '@/components/ui';
import type { DraftBlock } from '@/features/journal/hooks/useJournalNote';

const COPY: Record<DraftBlock, { message: string; discard: string }> = {
  changed: {
    message: 'This page was changed somewhere else, so your draft can’t be saved over it.',
    discard: 'Reload the saved page',
  },
  deleted: {
    message: 'This page was deleted somewhere else, so your draft has nowhere to be saved.',
    discard: 'Discard my draft',
  },
};

interface DraftBlockedNoticeProps {
  block: DraftBlock;
  onSaveAsNewPage: () => void;
  onDiscard: () => void;
}

/** The two ways on from a draft that can never be saved over its page. */
export function DraftBlockedNotice({ block, onSaveAsNewPage, onDiscard }: DraftBlockedNoticeProps) {
  const { message, discard } = COPY[block];
  return (
    <div role="alert" className="mx-auto mb-4 w-full max-w-[740px] px-8 lg:px-14">
      <div className="flex flex-wrap items-center gap-3 rounded-lg border border-border-default bg-surface px-3 py-2 text-sm text-text-primary">
        <p className="min-w-0 flex-1 basis-64">{message}</p>
        <Button type="button" size="sm" onClick={onSaveAsNewPage}>Keep my draft as a new page</Button>
        <Button type="button" size="sm" variant="ghost" onClick={onDiscard}>{discard}</Button>
      </div>
    </div>
  );
}
