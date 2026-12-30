import { StarterList } from '@/features/chat/components/StarterList';
import { useChatStartersQuery } from '@/features/chat/hooks/useChatStartersQuery';

/**
 * Suggested prompts for the empty chat state.
 *
 * When the backend has no model loaded to generate them, it returns an empty list and
 * this renders one plain line. It never fabricates a question — a made-up
 * "What do my 42 PDFs say about X?" is a promise about documents nobody read.
 *
 * Clicking fills the composer and focuses it rather than sending: a question
 * the reader has not read yet should not become a turn behind their back.
 *
 * `spaceId` is the space of the chat being shown, and the panel passes it down
 * rather than letting this component guess: the questions must come from the
 * documents this chat can actually read, not from the whole vault.
 */

interface ChatStartersProps {
  onPick: (_question: string) => void;
  spaceId?: string | null;
}

export function ChatStarters({ onPick, spaceId = null }: ChatStartersProps) {
  const { data, isLoading } = useChatStartersQuery(spaceId);

  // Nothing while loading: `ChatEmptyStateIngestDelta` already holds the space.
  if (isLoading || !data) return null;
  // The delta line already says "Nothing indexed yet."
  if (data.documentCount === 0) return null;

  const lead = data.documentCount === 1
    ? 'Ask something about your document.'
    : `Ask something about your ${data.documentCount.toLocaleString()} documents.`;

  const heading = (
    <div className="flex flex-col items-start gap-2.5">
      <span
        aria-hidden="true"
        className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent-muted text-accent shadow-control ring-1 ring-inset ring-accent/20"
      >
        <svg viewBox="0 0 24 24" fill="none" className="h-4 w-4">
          <path d="M12 2.75 20.25 7.5 12 12.25 3.75 7.5 12 2.75Z" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" />
          <path d="M3.75 12 12 16.75 20.25 12" stroke="currentColor" strokeOpacity="0.6" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
          <path d="M3.75 16.5 12 21.25 20.25 16.5" stroke="currentColor" strokeOpacity="0.32" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
          <circle cx="12" cy="7.5" r="1.45" fill="currentColor" />
        </svg>
      </span>
      <p
        className="font-serif text-[22px] font-medium leading-[1.25] tracking-[-0.018em] text-text-primary"
        style={{ fontOpticalSizing: 'auto', fontVariationSettings: "'opsz' 36" }}
      >
        {lead}
      </p>
    </div>
  );

  if (data.starters.length === 0) {
    return heading;
  }

  return (
    <div>
      {heading}
      <StarterList
        starters={data.starters.map((starter) => starter.question)}
        onPick={onPick}
        className="mt-5"
      />
    </div>
  );
}
