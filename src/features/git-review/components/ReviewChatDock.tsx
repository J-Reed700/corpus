import { SplitHandle } from '@/components/ui/layout/SplitHandle';
import { cn } from '@/lib/dom/utils';

import { ReviewChat } from './ReviewChat';

import type { DomainComparisonSpecDto, ReviewLensDto } from '../api/reviewTypes';
import type { ReviewThreads } from '../hooks/useReviewThread';

export interface ReviewChatDockProps {
  reviewId: string;
  threads: ReviewThreads;
  focusRequest: number;
  comparison: DomainComparisonSpecDto | undefined;
  lens: ReviewLensDto | undefined;
  chatSide: 'left' | 'right';
  wideChat: boolean;
  chatPx: number;
  chatMin: number;
  chatMax: number;
  onResize: (width: number) => void;
  onReset: () => void;
  onToggleExpand: () => void;
}

/** Resizable docked review chat column (mounted left or right of the diff canvas). */
export function ReviewChatDock({
  reviewId,
  threads,
  focusRequest,
  comparison,
  lens,
  chatSide,
  wideChat,
  chatPx,
  chatMin,
  chatMax,
  onResize,
  onReset,
  onToggleExpand,
}: ReviewChatDockProps) {
  return (
    <>
      {!wideChat && chatSide === 'right' && (
        <SplitHandle
          label="Resize chat"
          width={chatPx}
          min={chatMin}
          max={chatMax}
          side={-1}
          onResize={onResize}
          onReset={onReset}
        />
      )}
      <section
        aria-label="Chat about this review"
        data-expanded={wideChat || undefined}
        className={cn(
          'h-full border-border-subtle',
          wideChat ? 'min-w-0 flex-1' : 'shrink-0',
          !wideChat && (chatSide === 'right' ? 'border-l' : 'border-r'),
        )}
        style={wideChat ? undefined : { width: chatPx }}
      >
        <ReviewChat
          reviewId={reviewId}
          threads={threads}
          focusRequest={focusRequest}
          comparison={comparison}
          lens={lens}
          expanded={wideChat}
          onToggleExpand={onToggleExpand}
        />
      </section>
      {!wideChat && chatSide === 'left' && (
        <SplitHandle
          label="Resize chat"
          width={chatPx}
          min={chatMin}
          max={chatMax}
          side={1}
          onResize={onResize}
          onReset={onReset}
        />
      )}
    </>
  );
}
