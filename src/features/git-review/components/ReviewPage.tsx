import { useCallback, useState } from 'react';

import { useSearchParams } from 'react-router';

import { FlipIn } from './FlipIn';
import { ForgeHostsDialog } from './forge/ForgeHostsDialog';
import { ForgeReviewProvider } from './forge/ForgeReviewContext';
import { ReviewStart } from './ReviewStart';
import { ReviewWorkspace } from './ReviewWorkspace';
import { useReview } from '../api/queries';
import { usePasteChangeRequest } from '../hooks/usePasteChangeRequest';
import { useReviewPaletteCommands } from '../hooks/useReviewPaletteCommands';
import { useReviewViewStore } from '../stores/reviewViewStore';

import './review.css';
import './zoom.css';

/**
 * Review: git changes, one column per file. With `?review=<id>` it opens that
 * review; otherwise it is the start screen, with `?root=<path>` asking for one
 * repository by name.
 */
export function ReviewPage() {
  const [params] = useSearchParams();
  const reviewId = params.get('review');
  const root = params.get('root');
  const flipPath = params.get('path');
  const cycleToolbar = useReviewViewStore((state) => state.cycleToolbar);
  const open = useReview(reviewId);
  useReviewPaletteCommands({ root: open.data?.root ?? root, reviewOpen: reviewId !== null, onToggleToolbar: cycleToolbar });
  const [hostsOpen, setHostsOpen] = useState(false);
  const needHost = useCallback(() => setHostsOpen(true), []);
  usePasteChangeRequest({ root: open.data?.root ?? root, onNeedsHost: needHost });

  return (
    <ForgeReviewProvider key={reviewId ?? ''} review={open.data}>
      {reviewId ? (
        <ReviewWorkspace key={reviewId} reviewId={reviewId} />
      ) : root !== null && flipPath !== null ? (
        <FlipIn
          key={`${root}:${flipPath}`}
          root={root}
          path={flipPath}
          line={params.get('line')}
          endLine={params.get('endLine')}
        />
      ) : (
        <ReviewStart root={root} />
      )}
      {hostsOpen && <ForgeHostsDialog onClose={() => setHostsOpen(false)} />}
    </ForgeReviewProvider>
  );
}
