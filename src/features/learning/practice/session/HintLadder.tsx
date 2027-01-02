import { useState } from 'react';

import { Check, Lightbulb } from 'lucide-react';

import { Button } from '@/components/ui/primitives/button';
import type * as Wire from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';

import type { KindCopy, KindView } from './kind';

const TOTAL_RUNGS = 4;

export interface HintLadderProps {
  session: Wire.PracticeSessionDto;
  copy: Pick<KindCopy, 'rung'>;
  HintMark: KindView['HintMark'];
  asking?: boolean;
  onAsk: () => void;
}

export function HintLadder({ session, copy, HintMark, asking = false, onAsk }: HintLadderProps) {
  const { hints, nextRung } = session;
  const [read, setRead] = useState<ReadonlySet<number>>(new Set());
  const latest = hints[hints.length - 1] as Wire.PracticeHintDto | undefined;
  const latestRead = latest === undefined || read.has(latest.ordinal);
  const totalSteps = Math.max(TOTAL_RUNGS, hints.length);
  const currentStep = Math.min(hints.length, totalSteps);

  return (
    <section aria-labelledby="practice-hints-heading" className="rounded-xl border border-border-subtle bg-surface p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="practice-hints-heading" className="m-0 font-sans text-base font-semibold tracking-tight text-text-primary">
          Stuck?
        </h2>
        <div className="flex items-center gap-2" aria-label={`Hint ${currentStep} of ${totalSteps}`}>
          <span className="font-mono text-xxs tabular-nums text-text-muted">
            Hint {currentStep} of {totalSteps}
          </span>
          <span className="flex items-center gap-1" aria-hidden="true">
            {Array.from({ length: totalSteps }, (_, index) => (
              <span
                key={index}
                className={cn(
                  'h-1.5 w-1.5 rounded-full transition-colors duration-150',
                  index < currentStep ? 'bg-accent' : 'bg-border-default',
                )}
              />
            ))}
          </span>
        </div>
      </div>
      <p className="m-0 mt-1 text-xs text-text-secondary">One hint at a time. Every hint says why it helps.</p>

      {hints.length > 0 ? (
        <ol className="m-0 mt-3 list-none space-y-2.5 p-0">
          {hints.map((hint) => (
            <li key={hint.ordinal} className="rounded-lg border border-border-subtle bg-surface-sunken p-3">
              <div className="flex items-center gap-2 text-xs font-semibold text-text-secondary">
                <Lightbulb className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
                <span>{copy.rung(hint.rung).name}</span>
              </div>
              <p className="m-0 mt-1.5 text-sm font-medium text-text-primary">{hint.text}</p>
              <p className="m-0 mt-1 text-xs text-text-secondary">Why: {hint.reason}</p>
              {HintMark ? <HintMark session={session} hint={hint} /> : null}
            </li>
          ))}
        </ol>
      ) : null}

      <div className="mt-3 flex flex-col items-start gap-1.5">
        {latestRead ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={asking}
            onClick={onAsk}
          >
            {asking ? 'Getting a hint…' : copy.rung(nextRung).ask}
          </Button>
        ) : (
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => latest && setRead((current) => new Set(current).add(latest.ordinal))}
            >
              <Check className="h-3.5 w-3.5 text-success-fg" aria-hidden="true" />
              <span>I&apos;ve read this</span>
            </Button>
            <span className="text-xs text-text-secondary">The next hint opens once you have read this one.</span>
          </>
        )}
      </div>
    </section>
  );
}
