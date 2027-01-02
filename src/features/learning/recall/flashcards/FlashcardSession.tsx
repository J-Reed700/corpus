import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { RotateCcw, Undo2 } from 'lucide-react';

import { PageHeader } from '@/components/ui/layout/PageHeader';
import { Button } from '@/components/ui/primitives/button';
import { CardText } from '@/features/learning/recall/CardText';
import { FlashcardSource } from '@/features/learning/recall/flashcards/FlashcardSource';
import {
  answer,
  answerSeconds,
  attemptsFor,
  CONFIDENCE_LABEL,
  type Confidence,
  formatSessionDuration,
  fromNow,
  keyPoints,
  MAX_ATTEMPTS,
  previewFsrsIntervals,
  RELEARN_GAP,
  type SessionQueue,
  startQueue,
  suggestedRating,
  summarize,
} from '@/features/learning/recall/flashcards/retrieval';
import { useReviewFlashcard } from '@/features/learning/recall/flashcards/useFlashcards';
import type { StudyCardDto, StudyRating } from '@/lib/bindings';
import { coveringModal } from '@/lib/dom/modalDialog';
import { cn } from '@/lib/dom/utils';
import { toast } from '@/stores/toastStore';


export type FlashcardMode = 'flashcard' | 'quiz';

const RATINGS: { rating: StudyRating; hint: string }[] = [
  { rating: 'again', hint: 'missed it' },
  { rating: 'hard', hint: 'with effort' },
  { rating: 'good', hint: 'got it' },
  { rating: 'easy', hint: 'instantly' },
];
const CONFIDENCES: Confidence[] = ['guess', 'unsure', 'sure'];

interface UndoSnapshot {
  queue: SessionQueue;
  cardId: string;
  previousDue: number | undefined;
  previousBanked: number;
  ended: boolean;
}

type FeedbackCue =
  | { kind: 'success'; nonce: number }
  | { kind: 'again'; returnsIn: number; nonce: number }
  | { kind: 'undo'; nonce: number };

function clock(seconds: number) {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

function capitalized(value: string) {
  return value[0].toUpperCase() + value.slice(1);
}

/** Counts up while a card is being answered, against the time to aim for. */
function AnswerClock({ seconds }: { seconds: number }) {
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    const started = Date.now();
    const timer = window.setInterval(() => setElapsed(Math.floor((Date.now() - started) / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const over = elapsed > seconds;
  const ratio = Math.min(1, seconds > 0 ? elapsed / seconds : 0);
  return <div className="mt-6 flex items-center gap-3 text-xs text-text-muted">
    <span>Answer aloud and in full, as you would if asked</span>
    <span className={cn('tabular-nums', over && 'font-medium text-text-primary')} aria-live="off">{clock(elapsed)} / {clock(seconds)}</span>
    <span className="h-1 flex-1 overflow-hidden rounded-full bg-surface-raised" aria-hidden="true">
      <span
        className={cn('block h-full w-full origin-left transition-transform duration-150 ease-out motion-reduce:transition-none', over ? 'bg-text-muted' : 'bg-accent')}
        style={{ transform: `scaleX(${ratio})` }}
      />
    </span>
  </div>;
}

function Summary({ queue, mode, total, title, savedDue, targetAt, durationMs, intervalDaysBanked, missedCards, onReReviewMissed, onClose }: {
  queue: SessionQueue;
  mode: FlashcardMode;
  total: number;
  title: string;
  savedDue: Map<string, number>;
  targetAt?: number | null;
  durationMs: number;
  intervalDaysBanked: number;
  missedCards: StudyCardDto[];
  onReReviewMissed: (cards: StudyCardDto[]) => void;
  onClose: () => void;
}) {
  const summary = summarize(queue.attempts);
  const [now] = useState(() => Date.now());
  const missedTopics = [...new Set(queue.attempts.filter(attempt => attempt.rating === 'again').map(attempt => attempt.topic))];
  const nextDue = savedDue.size ? Math.min(...savedDue.values()) : null;
  const unit = mode === 'quiz' ? (total === 1 ? 'question' : 'questions') : (total === 1 ? 'card' : 'cards');
  const sure = summary.calibration.find(row => row.confidence === 'sure');
  const firstTryRetention = total > 0 ? Math.round((summary.recalledFirstTry / total) * 100) : 0;

  return <div className="studio-card-stage">
    <PageHeader title={mode === 'quiz' ? 'Practice complete' : 'Review complete'} meta={`${total} ${unit} · ${summary.recalledFirstTry} ${mode === 'quiz' ? 'correct' : 'recalled'} first try`} />
    <dl className="grid grid-cols-3 gap-3 text-center">
      <div className="rounded-xl border border-border-subtle bg-surface p-4">
        <dt className="text-xs text-text-muted">First try</dt>
        <dd className="mt-1 font-sans text-2xl font-semibold tabular-nums text-text-primary">{summary.recalledFirstTry}</dd>
        <dd className="mt-0.5 text-xxs tabular-nums text-text-muted">{firstTryRetention}% retention</dd>
      </div>
      <div className="rounded-xl border border-border-subtle bg-surface p-4">
        <dt className="text-xs text-text-muted">Relearned</dt>
        <dd className="mt-1 font-sans text-2xl font-semibold tabular-nums text-text-primary">{summary.relearned}</dd>
        <dd className="mt-0.5 text-xxs tabular-nums text-text-muted">{formatSessionDuration(durationMs)} total</dd>
      </div>
      <div className="rounded-xl border border-border-subtle bg-surface p-4">
        <dt className="text-xs text-text-muted">Still shaky</dt>
        <dd className="mt-1 font-sans text-2xl font-semibold tabular-nums text-text-primary">{summary.stillMissed.length}</dd>
        <dd className="mt-0.5 text-xxs tabular-nums text-text-muted">{intervalDaysBanked > 0 ? `+${intervalDaysBanked}d banked` : 'building intervals'}</dd>
      </div>
    </dl>
    {summary.relearned > 0 && <p className="mt-4 text-sm leading-relaxed text-text-secondary">Each missed card came back until you recalled it. Recalling it again in a later session is what makes it last.</p>}
    {summary.confidentErrors.length > 0 && <section className="mt-8 rounded-xl border border-accent/40 bg-accent/5 p-5">
      <h2 className="text-base font-medium text-text-primary">You were sure, and it was wrong</h2>
      <p className="mt-1 text-sm leading-relaxed text-text-secondary">These are the mistakes people fix best once they read the correction closely. Go over these answers once more now.</p>
      <ul className="mt-3 space-y-2 text-sm text-text-primary">{summary.confidentErrors.map(question => <li key={question}><CardText text={question} /></li>)}</ul>
    </section>}
    {sure && sure.total >= 2 && <p className="mt-6 text-sm text-text-secondary">When you said “I know this”, you were right {sure.right} of {sure.total} times.{sure.right < sure.total ? ' Treat that feeling as a hint, not proof: answer in full before you check.' : ''}</p>}
    {missedTopics.length > 0 && <div className="mt-8"><h2 className="mb-3 text-lg text-text-primary">Revisit</h2><ul className="space-y-2 text-sm text-text-secondary">{missedTopics.map(topic => <li key={topic}>{topic}</li>)}</ul></div>}
    <div className="mt-8 rounded-xl bg-surface-raised p-5 text-sm leading-relaxed text-text-secondary">
      <p className="font-medium text-text-primary">Your results and next review times are saved.</p>
      {targetAt && targetAt > now
        ? <p className="mt-1">Target {fromNow(targetAt, now)}{nextDue ? `; the next cards come due ${fromNow(nextDue, now)}` : ''}. Come back then for a short session rather than drilling on now: one correct recall in each of a few spaced sessions lasts far longer than many in one sitting. Fit one session in before you sleep and a short warm-up the morning of.</p>
        : nextDue ? <p className="mt-1">The next cards in {title} come due {fromNow(nextDue, now)}.</p> : null}
    </div>
    <div className="mt-8 flex flex-wrap items-center gap-2.5">
      {missedCards.length > 0 && (
        <Button onClick={() => onReReviewMissed(missedCards)}>
          <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
          Re-review {missedCards.length} missed
        </Button>
      )}
      <Button variant={missedCards.length > 0 ? 'outline' : 'default'} onClick={onClose}>Back to deck</Button>
    </div>
  </div>;
}

/**
 * A study session built on retrieval practice: answer from memory, say how
 * sure you are, then see the answer and rate the recall. A miss comes back
 * later in the session until it is recalled (see retrieval.ts for the
 * research behind each step).
 */
export function FlashcardSession({ cards, mode, title, onClose, targetAt }: { cards: StudyCardDto[]; mode: FlashcardMode; title: string; onClose: () => void; targetAt?: number | null }) {
  const sessionCards = useMemo(
    () => (mode === 'quiz' ? cards.filter(card => (card.format ?? 'multiple_choice') === 'multiple_choice' && card.options.length > 0) : cards),
    [cards, mode],
  );
  const [queue, setQueue] = useState(() => startQueue(sessionCards));
  const [ended, setEnded] = useState(false);
  const [confidence, setConfidence] = useState<Confidence | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  const [attemptText, setAttemptText] = useState('');
  const [covered, setCovered] = useState<Set<number>>(new Set());
  const [result, setResult] = useState<{ saved: StudyCardDto; rating: StudyRating } | null>(null);
  const [savedDue] = useState(() => new Map<string, number>());
  const [undoStack, setUndoStack] = useState<UndoSnapshot[]>([]);
  const [bankedDays, setBankedDays] = useState(0);
  const [feedbackCue, setFeedbackCue] = useState<FeedbackCue | null>(null);
  const [startedAt, setStartedAt] = useState(() => Date.now());
  const [completedAt, setCompletedAt] = useState<number | null>(null);
  const [cardTransitionKey, setCardTransitionKey] = useState(0);
  const reviewAttempt = useRef<{ signature: string; id: string } | null>(null);
  const [savedCardsById, setSavedCardsById] = useState<Map<string, StudyCardDto>>(
    () => new Map(sessionCards.map(item => [item.id, item])),
  );
  const review = useReviewFlashcard();
  const card = ended ? undefined : queue.pending[0];
  const total = new Set(queue.attempts.map(attempt => attempt.cardId).concat(queue.pending.map(item => item.id))).size;
  const done = total - new Set(queue.pending.map(item => item.id)).size;
  const attemptNumber = card ? attemptsFor(queue, card.id) : 0;
  // The card's place among distinct cards: a relearning card keeps its first place.
  const position = new Set(queue.attempts.map(attempt => attempt.cardId)).size + (attemptNumber === 0 ? 1 : 0);
  const points = card && mode === 'flashcard' ? keyPoints(card.answer) : [];
  const suggestion = suggestedRating(covered.size, points.length);
  const seconds = card && mode === 'flashcard' ? answerSeconds(card) : 0;
  const intervals = useMemo(
    () => (card && mode === 'flashcard'
      ? previewFsrsIntervals(card, { targetAt, inSessionRelearn: attemptNumber + 1 < MAX_ATTEMPTS })
      : null),
    [attemptNumber, card, mode, targetAt],
  );

  useEffect(() => {
    if (!feedbackCue) return;
    const delay = feedbackCue.kind === 'again' || feedbackCue.kind === 'undo' ? 2800 : 650;
    const timer = window.setTimeout(() => setFeedbackCue(null), delay);
    return () => window.clearTimeout(timer);
  }, [feedbackCue]);

  const advance = (saved: StudyCardDto, rating: StudyRating) => {
    const previousDue = savedDue.get(saved.id);
    const snapshot: UndoSnapshot = {
      queue,
      cardId: saved.id,
      previousDue,
      previousBanked: bankedDays,
      ended,
    };
    setSavedCardsById(current => {
      const next = new Map(current);
      next.set(saved.id, saved);
      return next;
    });
    savedDue.set(saved.id, saved.dueAt);
    const remainingOthers = Math.max(0, queue.pending.length - 1);
    const willRequeue = rating === 'again' && attemptNumber + 1 < MAX_ATTEMPTS;
    const returnsIn = Math.min(RELEARN_GAP, remainingOthers) + 1;
    setUndoStack(stack => [...stack.slice(-19), snapshot]);
    if (rating !== 'again') {
      const gained = Math.max(0, Math.round(saved.intervalDays - (card?.intervalDays ?? 0)));
      setBankedDays(current => current + Math.max(gained, saved.intervalDays > 0 ? Math.round(saved.intervalDays) : 0));
    }
    setFeedbackCue(
      rating === 'good' || rating === 'easy'
        ? { kind: 'success', nonce: Date.now() }
        : willRequeue
          ? { kind: 'again', returnsIn, nonce: Date.now() }
          : null,
    );
    const nextQueue = answer(queue, saved, rating, confidence);
    setQueue(nextQueue);
    if (nextQueue.pending.length === 0) setCompletedAt(Date.now());
    setCardTransitionKey(current => current + 1);
    setSelected(null); setRevealed(false); setConfidence(null); setAttemptText(''); setCovered(new Set()); setResult(null);
    reviewAttempt.current = null; review.reset();
  };

  const undoLast = () => {
    if (review.isPending || undoStack.length === 0) return;
    const last = undoStack[undoStack.length - 1];
    setUndoStack(stack => stack.slice(0, -1));
    if (last.previousDue === undefined) savedDue.delete(last.cardId);
    else savedDue.set(last.cardId, last.previousDue);
    setQueue(last.queue);
    setBankedDays(last.previousBanked);
    setEnded(last.ended);
    setCompletedAt(null);
    setSelected(null); setRevealed(false); setConfidence(null); setAttemptText(''); setCovered(new Set()); setResult(null);
    setCardTransitionKey(current => current + 1);
    setFeedbackCue({ kind: 'undo', nonce: Date.now() });
    reviewAttempt.current = null; review.reset();
    toast.info('Undid last rating', { message: 'Card restored to the session queue.' });
  };

  const restartWithMissed = (missed: StudyCardDto[]) => {
    setQueue(startQueue(missed));
    setEnded(false);
    setUndoStack([]);
    setBankedDays(0);
    setStartedAt(Date.now());
    setCompletedAt(null);
    setSelected(null); setRevealed(false); setConfidence(null); setAttemptText(''); setCovered(new Set()); setResult(null);
    setFeedbackCue(null);
    setCardTransitionKey(current => current + 1);
    reviewAttempt.current = null; review.reset();
  };

  const save = (rating: StudyRating, onSaved: (saved: StudyCardDto) => void) => {
    if (!card || review.isPending) return;
    const selectedOption = mode === 'quiz' ? selected : null;
    const signature = `${card.id}:${attemptNumber}:${rating}:${selectedOption ?? 'recall'}`;
    if (reviewAttempt.current?.signature !== signature) reviewAttempt.current = { signature, id: crypto.randomUUID() };
    review.mutate({ reviewId: reviewAttempt.current.id, cardId: card.id, expectedReviews: card.reviewCount, selectedOption, rating }, { onSuccess: onSaved });
  };
  const reveal = (level: Confidence | null) => {
    if (!card || review.isPending) return;
    setConfidence(level);
    if (mode === 'flashcard') { setRevealed(true); return; }
    if (selected === null) return;
    save('good', saved => {
      setResult({ saved, rating: selected === saved.correctIndex ? 'good' : 'again' });
      setRevealed(true);
    });
  };
  const rate = (rating: StudyRating) => {
    if (mode !== 'flashcard') return;
    save(rating, saved => {
      // A confident miss stays on screen until the learner has read the correction.
      if (rating === 'again' && confidence === 'sure') setResult({ saved, rating });
      else advance(saved, rating);
    });
  };

  // Full keyboard review loop: Space reveals, 1-3 confidence, 1-4 rating, A-D quiz options, Enter continues, Z / ⌘Z undoes.
  const keys = useRef<(event: KeyboardEvent) => void>(() => undefined);
  // An interview drill shows the session inside a dialog of its own.
  const sessionRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    keys.current = (event: KeyboardEvent) => {
      const key = event.key;
      const lower = key.toLowerCase();
      // Z or Cmd/Ctrl+Z undoes the last rating even on the summary screen.
      if (lower === 'z' && !event.altKey && !event.shiftKey) {
        if (undoStack.length > 0 && !review.isPending) {
          event.preventDefault();
          undoLast();
        }
        return;
      }
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (!card || review.isPending) return;

      // Enter advances past a confident miss or revealed quiz result.
      if (key === 'Enter' && result) {
        event.preventDefault();
        advance(result.saved, result.rating);
        return;
      }

      // Space flips/reveals the current card (or checks a selected quiz option).
      if (key === ' ' && !revealed) {
        if (mode === 'flashcard') {
          event.preventDefault();
          reveal(null);
          return;
        }
        if (mode === 'quiz' && selected !== null) {
          event.preventDefault();
          reveal(null);
          return;
        }
      }

      // Quiz A-D (and up to available options) selects an answer option directly.
      if (mode === 'quiz' && !revealed && lower.length === 1 && lower >= 'a' && lower <= 'z') {
        const optionIndex = lower.charCodeAt(0) - 97;
        if (optionIndex >= 0 && optionIndex < card.options.length) {
          event.preventDefault();
          setSelected(optionIndex);
          return;
        }
      }

      const index = Number(key) - 1;
      if (!revealed && index >= 0 && index < CONFIDENCES.length && (mode === 'flashcard' || selected !== null)) {
        event.preventDefault();
        reveal(CONFIDENCES[index]);
      } else if (revealed && mode === 'flashcard' && !result && index >= 0 && index < RATINGS.length) {
        event.preventDefault();
        rate(RATINGS[index].rating);
      }
    };
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (coveringModal(sessionRef.current)) return;
      const target = event.target;
      const typing = target instanceof Element
        ? target.closest('textarea, select, [contenteditable="true"], input:not([type="checkbox"]):not([type="radio"]):not([type="button"])')
        : null;
      if (typing) return;
      keys.current(event);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  if (mode === 'quiz' && cards.length > 0 && sessionCards.length === 0) return <>
    <PageHeader title="No quiz cards available" meta={title} />
    <p className="text-sm text-text-secondary">This deck contains recall cards. Review them as flashcards from the deck.</p>
    <Button className="mt-8" onClick={onClose}>Back to deck</Button>
  </>;

  // A session ended early counts only the cards it reached.
  if (!card) {
    const missedIds = [...new Set(queue.attempts.filter(attempt => attempt.rating === 'again').map(attempt => attempt.cardId))];
    const missedCards = missedIds.map(id => savedCardsById.get(id)).filter((item): item is StudyCardDto => Boolean(item));
    return <Summary
      queue={queue}
      mode={mode}
      total={ended ? new Set(queue.attempts.map(attempt => attempt.cardId)).size : total}
      title={title}
      savedDue={savedDue}
      targetAt={targetAt}
      durationMs={(completedAt ?? startedAt) - startedAt}
      intervalDaysBanked={bankedDays}
      missedCards={missedCards}
      onReReviewMissed={restartWithMissed}
      onClose={onClose}
    />;
  }

  const confidentMiss = result?.rating === 'again' && confidence === 'sure';
  const progressRatio = total > 0 ? Math.min(1, Math.max(0, done / total)) : 0;

  return <>
    <PageHeader
      title={mode === 'quiz' ? 'Practice quiz' : 'Flashcards'}
      meta={`${Math.min(position, total)} of ${total} · ${title}${attemptNumber > 0 ? ' · relearning' : ''}`}
      actions={<div className="flex items-center gap-1.5">
        {undoStack.length > 0 && (
          <Button variant="ghost" size="sm" disabled={review.isPending} onClick={undoLast} aria-label="Undo last rating" title="Undo last rating (Z)">
            <Undo2 className="h-3.5 w-3.5" aria-hidden="true" />
            <span>Undo</span>
            <kbd aria-hidden="true" className="ml-0.5 rounded border border-border-subtle bg-surface-sunken px-1 font-mono text-xxs text-text-muted">Z</kbd>
          </Button>
        )}
        <Button variant="ghost" disabled={review.isPending} onClick={() => { if (queue.attempts.length) { setCompletedAt(Date.now()); setEnded(true); } else { onClose(); } }}>End session</Button>
      </div>}
    />
    <div
      ref={sessionRef}
      className={cn(
        'mb-6 h-1 overflow-hidden rounded-full bg-surface-raised transition-colors duration-150',
        feedbackCue?.kind === 'success' && 'studio-progress-tick-success',
        feedbackCue?.kind === 'again' && 'studio-progress-tick-danger',
      )}
      role="progressbar"
      aria-label="Session progress"
      aria-valuenow={done}
      aria-valuemin={0}
      aria-valuemax={total}
    >
      <div
        className={cn(
          'h-full w-full origin-left transition-transform duration-150 ease-out motion-reduce:transition-none',
          feedbackCue?.kind === 'success' ? 'bg-success' : feedbackCue?.kind === 'again' ? 'bg-danger' : 'bg-accent',
        )}
        style={{ transform: `scaleX(${progressRatio})` }}
      />
    </div>
    {feedbackCue?.kind === 'again' && (
      <p role="status" className="studio-card-reveal mb-4 flex items-center gap-2 rounded-lg border-l-2 border-danger bg-danger-muted/40 px-3 py-1.5 text-xs text-danger-fg">
        <span>Re-queued · returns in {feedbackCue.returnsIn} {feedbackCue.returnsIn === 1 ? 'card' : 'cards'}</span>
      </p>
    )}
    {feedbackCue?.kind === 'undo' && (
      <p role="status" className="studio-card-reveal mb-4 rounded-lg border border-border-subtle bg-surface-raised px-3 py-1.5 text-xs text-text-secondary">
        Undid last rating · card restored to queue
      </p>
    )}
    <div
      key={`${card.id}:${cardTransitionKey}`}
      className={cn(
        'studio-card-stage rounded-xl',
        feedbackCue?.kind === 'again' && 'studio-edge-pulse-danger',
        feedbackCue?.kind === 'success' && 'studio-edge-pulse-success',
      )}
    >
      {attemptNumber > 0 && !revealed && <p className="mb-4 text-xs text-text-muted">Back again: you missed this earlier in the session. Answer it from memory once more.</p>}
      {(revealed || seconds > 0) && <p className="mb-4 text-xs text-text-muted">{card.topic}</p>}
      <div role="heading" aria-level={2} className="font-serif text-2xl leading-relaxed text-text-primary"><CardText text={card.question} /></div>
      {mode === 'flashcard' && !revealed && seconds > 0 && <AnswerClock key={`${card.id}:${attemptNumber}`} seconds={seconds} />}
      {mode === 'flashcard' && !revealed && <label className="mt-6 block text-xs text-text-muted">
        Your answer <span className="text-text-muted">· committing to one before you look is what makes it stick</span>
        <textarea value={attemptText} onChange={event => setAttemptText(event.target.value)} rows={seconds > 0 ? 6 : 3} placeholder={seconds > 0 ? 'Say it aloud, or type the outline of your answer…' : 'Type what you remember…'} className="mt-2 w-full resize-y rounded-md border border-border-subtle bg-bg px-3 py-2.5 text-sm leading-6 text-text-primary outline-hidden focus:border-accent" />
      </label>}
      {mode === 'quiz' && <fieldset className="mt-8 space-y-2" disabled={review.isPending || revealed}>
        <legend className="sr-only">Choose an answer</legend>
        {card.options.map((option, i) => <label key={i} className={cn('flex cursor-pointer items-start gap-3 rounded-md border p-4 text-sm leading-relaxed text-text-primary transition-colors duration-150', selected === i ? 'border-accent bg-accent-muted' : 'border-border-subtle hover:border-border-default', revealed && i === card.correctIndex && 'border-accent')}>
          <input type="radio" name="study-answer" checked={selected === i} onChange={() => setSelected(i)} className="mt-1 accent-accent" />
          <span className="flex-1"><span className="mr-2 font-mono text-xxs text-text-muted">{String.fromCharCode(65 + i)}.</span>{' '}{option}{revealed && i === card.correctIndex && <span className="ml-2 font-medium text-accent">Correct answer</span>}</span>
        </label>)}
      </fieldset>}
      {revealed && <div className="studio-card-reveal mt-8 border-t border-border-subtle pt-6" aria-live="polite">
        {attemptText.trim() && <div className="mb-6 rounded-md bg-surface-raised p-4"><h3 className="mb-2 text-xs font-medium uppercase tracking-wider text-text-muted">Your answer</h3><p className="whitespace-pre-wrap text-sm leading-relaxed text-text-secondary">{attemptText.trim()}</p></div>}
        <h3 className="mb-3 text-sm font-medium text-text-secondary">{mode === 'quiz' ? result?.rating === 'good' ? 'Correct' : 'Review this answer' : points.length ? 'What a strong answer covers' : 'Answer'}</h3>
        {mode === 'flashcard' && points.length > 0 && <fieldset disabled={review.isPending || Boolean(result)}>
          <legend className="mb-3 text-xs text-text-muted">Tick each point your answer covered.</legend>
          <ul className="space-y-2">{points.map((point, index) => <li key={index}><label className="flex cursor-pointer items-start gap-3 rounded-md border border-border-subtle p-3 text-sm leading-relaxed text-text-primary">
            <input type="checkbox" checked={covered.has(index)} onChange={() => setCovered(current => { const next = new Set(current); if (next.has(index)) next.delete(index); else next.add(index); return next; })} className="mt-1 accent-accent" />
            <CardText text={point} />
          </label></li>)}</ul>
        </fieldset>}
        {mode === 'flashcard' && points.length === 0 && <CardText className="mb-4 text-lg leading-relaxed text-text-primary" text={card.answer} />}
        {card.explanation && <details className="mt-5" open={points.length === 0 || mode === 'quiz'}><summary className="cursor-pointer text-sm text-text-secondary">{points.length ? 'The full guide' : 'Explanation'}</summary><CardText className="mt-3 text-sm leading-relaxed text-text-secondary" text={card.explanation} /></details>}
        <FlashcardSource sources={card.citations?.length ? card.citations : [card.source]} />
        {confidentMiss && <div role="note" className="mt-6 rounded-xl border border-accent/40 bg-accent/5 p-4 text-sm leading-relaxed text-text-primary"><strong>You were sure, and it was wrong.</strong> This is the kind of error that is easiest to fix right now: read the answer once more and note exactly where yours went off. It will come back later in this session.</div>}
      </div>}
    </div>
    {review.isError && <p role="alert" className="mt-4 text-sm text-danger-fg">Couldn’t save this review: {review.error.message}</p>}
    <div className="mt-8 flex flex-wrap items-center justify-end gap-2">
      {!revealed && <>
        <span className="mr-auto text-xs text-text-muted">
          {mode === 'quiz' && selected === null
            ? 'Choose an answer (A–D), then say how sure you are.'
            : mode === 'flashcard'
              ? 'How sure are you? Press Space to reveal or 1–3 to log confidence.'
              : 'How sure are you? Press Space or 1–3 to check.'}
        </span>
        {CONFIDENCES.map((level, index) => <Button key={level} variant={level === 'unsure' ? 'default' : 'secondary'} disabled={review.isPending || (mode === 'quiz' && selected === null)} onClick={() => reveal(level)} aria-label={`${mode === 'quiz' ? 'Check answer' : 'Reveal answer'}: ${CONFIDENCE_LABEL[level]}`}>
          <kbd aria-hidden="true" className="mr-1 rounded border border-current/20 px-1 font-mono text-xxs opacity-70">{index + 1}</kbd>{CONFIDENCE_LABEL[level]}
        </Button>)}
      </>}
      {mode === 'flashcard' && revealed && !result && <>
        {suggestion && <span className="mr-auto text-xs text-text-muted">You covered {covered.size} of {points.length}: that suggests {capitalized(suggestion)}.</span>}
        {RATINGS.map(({ rating, hint }, index) => {
          const preview = intervals?.[rating]?.label;
          return (
            <Button
              key={rating}
              variant={rating === (suggestion ?? 'good') ? 'default' : 'secondary'}
              disabled={review.isPending}
              onClick={() => rate(rating)}
              aria-label={capitalized(rating)}
              title={`${capitalized(rating)}: ${hint}${preview ? ` · next ${preview}` : ''} (${index + 1})`}
            >
              <kbd aria-hidden="true" className="mr-1 rounded border border-current/20 px-1 font-mono text-xxs opacity-70">{index + 1}</kbd>
              <span>{capitalized(rating)}</span>
              {preview && <span aria-hidden="true" className="ml-1 font-mono text-xxs opacity-75">{preview}</span>}
            </Button>
          );
        })}
      </>}
      {mode === 'flashcard' && result && (
        <Button onClick={() => advance(result.saved, result.rating)} aria-label="Continue">
          <span>Continue</span>
          <kbd aria-hidden="true" className="ml-1 rounded border border-current/20 px-1 font-mono text-xxs opacity-70">↵</kbd>
        </Button>
      )}
      {mode === 'quiz' && revealed && result && (
        <Button
          onClick={() => advance(result.saved, result.rating)}
          aria-label={queue.pending.length === 1 && result.rating === 'good' ? 'Finish practice' : 'Next question'}
        >
          <span>{queue.pending.length === 1 && result.rating === 'good' ? 'Finish practice' : 'Next question'}</span>
          <kbd aria-hidden="true" className="ml-1 rounded border border-current/20 px-1 font-mono text-xxs opacity-70">↵</kbd>
        </Button>
      )}
    </div>
  </>;
}
