import { useEffect, useState } from 'react';

import { useApi } from '@/contexts/ApiContext';
import type * as Wire from '@/lib/bindings';

import { sessionApi } from './sessionApi';

/** The session's clock: open while the page is visible, closed when it hides or the screen leaves an unfinished session. */
export function useSessionClock(
  programId: string,
  initial: Wire.PracticeSessionDto,
  isFinished: () => boolean,
) {
  const api = useApi();
  const { sessionId } = initial;
  const [clock, setClock] = useState(initial.clock);
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (initial.finished) return;
    const set = (open: boolean) => {
      sessionApi
        .setClock({ programId, sessionId, open }, api)
        .then((result) => {
          if (result.ok) {
            setClock(result.data);
            setNowMs(Date.now());
          }
        })
        .catch(() => undefined);
    };
    if (!document.hidden) set(true);
    const onVisibility = () => set(!document.hidden);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      if (!isFinished()) set(false);
    };
  }, [api, initial.finished, isFinished, programId, sessionId]);

  const elapsedMs = clock.activeMs + (clock.openSince != null ? Math.max(0, nowMs - clock.openSince) : 0);

  return { clock, elapsedMs };
}
