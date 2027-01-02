import { memo, useState } from 'react';

import { openExternalUrl } from '@/utils/ui/openExternalUrl';

import { figureCredit, type ChatFigure } from '../extensions/chatImage';

const CHAT_IMAGE_REF = /^img-\d+$/;

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return url;
  }
}

export interface ChatFigureViewProps {
  src: string;
  alt: string;
  figures: readonly ChatFigure[];
  pending: boolean;
  citationsVisible: boolean;
  onOpen: (_figure: ChatFigure) => void;
}

/**
 * Pure-React picture renderer for chat answers matching `ChatImageView`.
 * Only `img-N` refs present in the answer's own `figures` list render an `<img>`;
 * arbitrary external URLs, data URIs, and missing refs render quiet placeholders.
 */
export const ChatFigureView = memo(({
  src,
  alt,
  figures,
  pending,
  citationsVisible,
  onOpen,
}: ChatFigureViewProps) => {
  const [failedUrl, setFailedUrl] = useState<string | null>(null);

  const isRef = CHAT_IMAGE_REF.test(src);
  const figure = isRef ? figures.find((candidate) => candidate.ref === src) : undefined;
  const state = !isRef
    ? 'external'
    : !figure
      ? (pending ? 'pending' : 'missing')
      : failedUrl === figure.url
        ? 'missing'
        : 'shown';

  if (state !== 'shown' || !figure) {
    const message = state === 'external'
      ? 'External images are not shown here'
      : state === 'pending'
        ? 'Fetching the picture…'
        : 'Picture not available';
    return (
      <span className="chat-figure" data-state={state}>
        <span className="chat-figure-placeholder">
          <span className="chat-figure-placeholder-message">{message}</span>
          {alt.trim() ? <span className="chat-figure-placeholder-alt">{alt}</span> : null}
        </span>
      </span>
    );
  }

  const credit = figureCredit(figure);
  const sourceUrl = figure.sourceUrl && /^https?:\/\//i.test(figure.sourceUrl) ? figure.sourceUrl : null;

  return (
    <span className="chat-figure" data-state="shown">
      <button
        type="button"
        className="chat-figure-open"
        aria-label={`Enlarge picture: ${figure.caption}`}
        onClick={(event) => {
          event.preventDefault();
          onOpen(figure);
        }}
      >
        <img
          src={figure.url}
          width={figure.width}
          height={figure.height}
          alt={figure.caption}
          loading="lazy"
          decoding="async"
          onError={() => setFailedUrl(figure.url)}
        />
      </button>
      <span className="chat-figure-caption">
        <span className="chat-figure-text">{figure.caption}</span>
        {citationsVisible && figure.citationNumber !== null ? (
          <>
            {' '}
            <span
              className="cite-chip"
              data-cite={String(figure.citationNumber)}
              role="button"
              tabIndex={0}
              aria-label={`Citation ${figure.citationNumber}`}
            >
              [{figure.citationNumber}]
            </span>
          </>
        ) : sourceUrl ? (
          <>
            {' '}
            <a
              className="chat-figure-source"
              href={sourceUrl}
              target="_blank"
              rel="noopener noreferrer"
              onClick={(event) => {
                event.preventDefault();
                void openExternalUrl(sourceUrl);
              }}
              onAuxClick={(event) => {
                if (event.button === 1) {
                  event.preventDefault();
                  void openExternalUrl(sourceUrl);
                }
              }}
            >
              {figure.sourceTitle ?? hostOf(sourceUrl)}
            </a>
          </>
        ) : null}
        {credit ? <span className="chat-figure-credit">{credit}</span> : null}
      </span>
    </span>
  );
});

ChatFigureView.displayName = 'ChatFigureView';
